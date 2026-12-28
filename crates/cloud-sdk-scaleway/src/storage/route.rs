use cloud_sdk::{
    authentication::{AuthenticationScope, MAX_SCOPE_VALUE_BYTES},
    transport::{
        EndpointIdentity, MAX_ENDPOINT_HOST_BYTES, MAX_REQUEST_TARGET_BYTES, RequestTarget,
    },
};
use core::fmt::{self, Write};

use super::{
    Action, Error, Result, Text,
    text::{Build, bounded},
};
use crate::{
    endpoint::{AuthenticationBinding, Destination, S3Address},
    identity::{BucketName, ProjectId, Region},
};

/// Unescaped object identity, never a URL or an already encoded path.
///
/// Rejects keys that would require ambiguous separators or path normalization
/// at the neutral transport boundary, rather than rewriting the key.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ObjectKey<'a>(&'a str);

impl<'a> ObjectKey<'a> {
    /// Validate a UTF-8 key, bounded by 1024 encoded UTF-8 bytes before URL escaping.
    pub fn new(value: &'a str) -> Result<Self> {
        bounded(value, 1024)?;
        if value.starts_with('/')
            || value.contains("//")
            || value.contains(['%', '?', '#', '\\'])
            || value.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err(Error::Input);
        }
        Ok(Self(value))
    }

    /// Exact, unnormalized key supplied by the caller.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.0
    }
}

impl fmt::Debug for ObjectKey<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ObjectKey([redacted])")
    }
}

/// Caller-owned stable storage for the official origin and credential audience.
pub struct EndpointStorage {
    host: [u8; MAX_ENDPOINT_HOST_BYTES],
    scope: [u8; MAX_SCOPE_VALUE_BYTES],
}

impl EndpointStorage {
    /// Allocate no heap storage.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            host: [0; MAX_ENDPOINT_HOST_BYTES],
            scope: [0; MAX_SCOPE_VALUE_BYTES],
        }
    }
}

impl Default for EndpointStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for EndpointStorage {
    fn drop(&mut self) {
        cloud_sdk_sanitization::sanitize_bytes(&mut self.host);
        cloud_sdk_sanitization::sanitize_bytes(&mut self.scope);
    }
}

/// A project-scoped regional S3 client. No custom origins or inferred buckets.
#[derive(Clone, Copy)]
pub struct Storage<'a> {
    pub(super) destination: Destination<'a>,
    pub(super) binding: AuthenticationBinding<'a>,
    pub(super) project: ProjectId<'a>,
    pub(super) region: Region,
    pub(super) address: S3Address<'a>,
    pub(super) owner: Option<&'a str>,
    pub(super) locked: bool,
}

impl<'a> Storage<'a> {
    /// Derive the exact official HTTPS origin and IAM project scope.
    pub fn new(
        project: ProjectId<'a>,
        region: Region,
        address: S3Address<'a>,
        scratch: &'a mut EndpointStorage,
    ) -> Result<Self> {
        let destination = Destination::s3(project, region, address, &mut scratch.host)
            .map_err(|_| Error::Scope)?;
        let binding = destination
            .authentication(&mut scratch.scope)
            .map_err(|_| Error::Scope)?;
        Ok(Self {
            destination,
            binding,
            project,
            region,
            address,
            owner: None,
            locked: false,
        })
    }

    /// Actual endpoint the executor must verify before handoff.
    #[must_use]
    pub const fn endpoint(self) -> EndpointIdentity<'a> {
        self.destination.identity()
    }

    /// Credential admission scope. Derive independently from trusted IAM
    /// configuration; never relabel credentials to match an incoming request.
    #[must_use]
    pub fn scope(self) -> AuthenticationScope<'a> {
        self.binding.scope()
    }

    /// C7 scope of this independently configured origin, project and audience.
    /// Use the trusted credential configuration, not an incoming request.
    pub fn credential_scope(self) -> Result<crate::credentials::CredentialScope<'a>> {
        self.binding.credential_scope().map_err(|_| Error::Scope)
    }

    /// Exact project selected by the caller.
    #[must_use]
    pub const fn project(self) -> ProjectId<'a> {
        self.project
    }

    /// Region selected before discovery. Responses never change it.
    #[must_use]
    pub const fn region(self) -> Region {
        self.region
    }

    /// The bound bucket, or none for a service root.
    #[must_use]
    pub const fn bucket(self) -> Option<BucketName<'a>> {
        match self.address {
            S3Address::Regional => None,
            S3Address::Path(bucket) | S3Address::VirtualHosted(bucket) => Some(bucket),
        }
    }

    /// Inspect the bound action path and fixed subresource before operation-specific
    /// parameters. This diagnostic result is not an executable request.
    pub fn route(self, action: Action, key: Option<ObjectKey<'_>>) -> Result<Text> {
        let template = action.template();
        if self.bucket().is_some() != template.contains("{Bucket}")
            || key.is_some() != template.contains("{Key+}")
        {
            return Err(Error::Scope);
        }
        let mut target = Build::new(MAX_REQUEST_TARGET_BYTES);
        target.write_char('/')?;
        if let S3Address::Path(bucket) = self.address {
            target.write_str(bucket.as_str())?;
            if key.is_some() {
                target.write_char('/')?;
            }
        }
        if let Some(key) = key {
            target.component(key.0, true)?;
        }
        if let Some((_, query)) = template.split_once('?') {
            write!(target, "?{query}")?;
        }
        self.checked_target(&target.0)?;
        Ok(target.0)
    }

    pub(super) fn checked_target<'b>(&self, target: &'b Text) -> Result<RequestTarget<'b>> {
        let target = RequestTarget::new(target.as_str()).map_err(|_| Error::Input)?;
        self.destination.bind(target).map_err(|_| Error::Scope)?;
        Ok(target)
    }
}
