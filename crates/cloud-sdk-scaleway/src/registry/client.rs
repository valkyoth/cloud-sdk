use core::fmt;

use crate::{cost::CostApproval, workflow::OperationPolicy};
use cloud_sdk::{
    operation::PreparedRequest,
    transport::{BoundTransport, MAX_RAW_RESPONSE_BODY_BYTES},
};

use super::{
    Blob, BlobData, Digest, Error, Failure, Manifest, Metadata, Operation, Reference, Repository,
    Upload,
    request::{Action, Plan},
    response::{self, Decode},
    target::Target,
};

/// Shared, stateless client. The transport must be bound to the exact official
/// HTTPS origin and enforce the neutral one-attempt, no-redirect contract.
pub struct Client<'a, T: ?Sized> {
    repo: Repository<'a>,
    transport: &'a T,
}

/// A single-use typed operation. The body can expire independently of the
/// client and any upload session returned on success.
#[must_use]
pub struct Call<'a, 'body, T: ?Sized, R> {
    pub(super) transport: &'a T,
    pub(super) plan: Plan<'a>,
    pub(super) body: &'body [u8],
    pub(super) decode: Decode<'a, R>,
    pub(super) approval: Option<CostApproval<'body>>,
}

/// An immutable proposed change. No execution method exists until the caller
/// confirms the mutation and its potential storage cost.
#[must_use]
pub struct Write<'a, 'body, T: ?Sized, R>(Call<'a, 'body, T, R>);

impl<'a, 'body, T: ?Sized, R> Write<'a, 'body, T, R> {
    /// Returns the exact proposed operation.
    #[must_use]
    pub fn operation(&self) -> Operation {
        self.0.operation()
    }

    /// Returns the selected project, origin and repository.
    #[must_use]
    pub const fn repository(&self) -> Repository<'a> {
        self.0.plan.repo
    }

    /// Returns the exact size of the body of this attempt.
    #[must_use]
    pub const fn body_len(&self) -> usize {
        self.0.body.len()
    }

    /// Consume one price review for this immutable change. The validity
    /// interval is checked at dispatch. Publishing by tag may move an existing tag.
    pub fn confirm_mutation_and_cost<'op>(self, approval: CostApproval<'op>) -> Call<'a, 'op, T, R>
    where
        'body: 'op,
    {
        Call {
            approval: Some(approval),
            ..self.0
        }
    }
}

impl<T: ?Sized, R> Call<'_, '_, T, R> {
    /// Returns the operation to be dispatched exactly once.
    #[must_use]
    pub fn operation(&self) -> Operation {
        self.plan.action.operation()
    }

    pub(super) fn authorize_cost(
        &self,
        approval: Option<CostApproval<'_>>,
        prepared: PreparedRequest<'_>,
    ) -> Result<(), Failure> {
        let op = self.operation();
        let metadata = op.metadata().map_err(Failure::not_sent)?;
        let destination = self.plan.repo.destination();
        let policy = OperationPolicy::new(destination.service(), op.id(), op.method(), metadata);
        match approval {
            Some(approval) => approval
                .spend(policy, destination, prepared)
                .map_err(|error| Failure::not_sent(Error::Cost(error))),
            None => policy
                .bind(prepared)
                .and_then(|bound| bound.read())
                .map(|_| ())
                .map_err(|_| Failure::not_sent(Error::Policy)),
        }
    }
}

impl<T: ?Sized, R> fmt::Debug for Call<'_, '_, T, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("operation", &self.operation())
            .finish_non_exhaustive()
    }
}

impl<'a, T: BoundTransport + ?Sized> Client<'a, T> {
    /// Verifies the configured transport now and again immediately before dispatch.
    pub fn new(repo: Repository<'a>, transport: &'a T) -> Result<Self, Error> {
        repo.destination()
            .verify_transport(transport)
            .map_err(|_| Error::Binding)?;
        Ok(Self { repo, transport })
    }

    /// Returns the repository selected by trusted configuration.
    #[must_use]
    pub const fn repository(&self) -> Repository<'a> {
        self.repo
    }

    pub(super) fn call<'b, R>(
        &self,
        action: Action,
        target: Target,
        range: Option<Target>,
        body: &'b [u8],
        decode: Decode<'a, R>,
    ) -> Call<'a, 'b, T, R> {
        Call {
            approval: None,
            transport: self.transport,
            plan: Plan {
                repo: self.repo,
                action,
                target,
                range,
            },
            body,
            decode,
        }
    }

    fn blob_target(&self, digest: Digest) -> Result<Target, Error> {
        Target::build(format_args!("/v2/{}/blobs/{digest}", self.repo.name()))
    }

    fn manifest_target(&self, reference: Reference<'_>) -> Result<Target, Error> {
        Target::build(format_args!(
            "/v2/{}/manifests/{reference}",
            self.repo.name()
        ))
    }

    /// Probe the registry v2 endpoint. A challenge is returned as a typed
    /// HTTP rejection and never initiates a login.
    pub fn check(&self) -> Result<Call<'a, 'static, T, ()>, Error> {
        let target = Target::build(format_args!("/v2/"))?;
        Ok(self.call(Action::Check, target, None, &[], response::check))
    }

    /// Inspect blob metadata without requesting the content.
    pub fn head_blob(&self, digest: Digest) -> Result<Call<'a, 'static, T, Metadata>, Error> {
        let target = self.blob_target(digest)?;
        Ok(self.call(
            Action::HeadBlob(digest),
            target,
            None,
            &[],
            response::metadata,
        ))
    }

    /// Get and verify a blob within an explicit in-memory byte budget.
    pub fn get_blob(
        &self,
        digest: Digest,
        max_bytes: usize,
    ) -> Result<Call<'a, 'static, T, BlobData>, Error> {
        self.download(digest, max_bytes, None)
    }

    /// Get and verify both digest and exact length, for example from an OCI
    /// descriptor. Only the configured registry is ever queried.
    pub fn get_exact_blob(&self, expected: Blob) -> Result<Call<'a, 'static, T, BlobData>, Error> {
        let bytes = usize::try_from(expected.size).map_err(|_| Error::Limit)?;
        self.download(expected.digest, bytes, Some(expected.size))
    }

    fn download(
        &self,
        digest: Digest,
        max: usize,
        size: Option<u64>,
    ) -> Result<Call<'a, 'static, T, BlobData>, Error> {
        if max > MAX_RAW_RESPONSE_BODY_BYTES {
            return Err(Error::Limit);
        }
        let target = self.blob_target(digest)?;
        Ok(self.call(
            Action::GetBlob(digest, max, size),
            target,
            None,
            &[],
            response::blob,
        ))
    }

    /// Inspect manifest or index metadata by immutable digest or mutable tag.
    pub fn head_manifest(
        &self,
        reference: Reference<'_>,
    ) -> Result<Call<'a, 'static, T, Metadata>, Error> {
        let target = self.manifest_target(reference)?;
        Ok(self.call(
            Action::HeadManifest(reference.digest()),
            target,
            None,
            &[],
            response::metadata,
        ))
    }

    /// Fetch, verify and parse the exact representation negotiated on the wire.
    pub fn get_manifest(
        &self,
        reference: Reference<'_>,
    ) -> Result<Call<'a, 'static, T, Manifest>, Error> {
        let target = self.manifest_target(reference)?;
        Ok(self.call(
            Action::GetManifest(reference.digest()),
            target,
            None,
            &[],
            response::manifest,
        ))
    }

    /// Begin an upload for a preselected digest and length. No remote mount,
    /// arbitrary source URL or existing session is accepted.
    pub fn start_upload(&self, expected: Blob) -> Result<Write<'a, 'static, T, Upload<'a>>, Error> {
        if expected.size > cloud_sdk::transport::MAX_STREAM_BYTES {
            return Err(Error::Limit);
        }
        let target = Target::build(format_args!("/v2/{}/blobs/uploads/", self.repo.name()))?;
        Ok(Write(self.call(
            Action::Start(expected),
            target,
            None,
            &[],
            response::upload,
        )))
    }

    /// Submit one nonempty chunk. The previous session is consumed, including
    /// on local failure, cancellation and uncertain delivery.
    pub fn append_chunk<'b>(
        &self,
        upload: Upload<'a>,
        bytes: &'b [u8],
    ) -> Result<Write<'a, 'b, T, Upload<'a>>, Error> {
        let chunk = upload.chunk(self.repo, bytes, false)?;
        Ok(Write(self.call(
            Action::Append(chunk.progress),
            chunk.target,
            chunk.range,
            bytes,
            response::upload,
        )))
    }

    /// Close the upload after validating the whole blob locally. Pass an
    /// empty slice if the final bytes were already sent with PATCH.
    pub fn finish_upload<'b>(
        &self,
        upload: Upload<'a>,
        last: &'b [u8],
    ) -> Result<Write<'a, 'b, T, Blob>, Error> {
        let expected = upload.expected();
        let chunk = upload.chunk(self.repo, last, true)?;
        Ok(Write(self.call(
            Action::Finish(expected),
            chunk.target,
            chunk.range,
            last,
            response::published,
        )))
    }

    /// Publish a validated manifest or index byte-for-byte. Supplying a
    /// digest requires that digest to match before dispatch.
    pub fn put_manifest<'b>(
        &self,
        reference: Reference<'_>,
        manifest: &'b Manifest,
    ) -> Result<Write<'a, 'b, T, Blob>, Error> {
        let blob = manifest.content();
        blob.digest.check(reference.digest())?;
        let target = self.manifest_target(reference)?;
        let action = Action::Publish(manifest.kind(), blob);
        Ok(Write(self.call(
            action,
            target,
            None,
            manifest.as_bytes(),
            response::published,
        )))
    }
}
