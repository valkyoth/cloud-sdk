use core::fmt;
use std::sync::{Arc, RwLock};

use cloud_sdk::authentication::{AuthenticatedRequest, CredentialGeneration};
use cloud_sdk::transport::{
    BoundTransport, HeaderName, MAX_HEADER_VALUE_BYTES, MAX_REQUEST_HEADERS, RequestHeader,
    RequestHeaders, TransportFailure, TransportRequest,
};
use cloud_sdk_sanitization::SecretBuffer;

use super::authentication::validate_authentication;
use super::secret_header::SanitizedHeaderValue;
use super::{
    AuthenticatedTransportFailure, CredentialStateError, CredentialUpdateError, HttpsEndpoint,
    NamedHeaderCredentialScope, TransportError, map_authentication_error,
};

#[cfg(test)]
mod tests;

/// Maximum bytes in one unprefixed named-header token.
pub const MAX_NAMED_HEADER_TOKEN_BYTES: usize = MAX_HEADER_VALUE_BYTES;

/// A token could not be admitted into protected adapter storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NamedHeaderTokenError {
    /// The token was empty.
    Empty,
    /// The token exceeded [`MAX_NAMED_HEADER_TOKEN_BYTES`].
    TooLong,
    /// The token contained a comma, whitespace, control, or non-ASCII byte.
    InvalidByte,
    /// Adapter-owned secret storage could not be allocated.
    AllocationFailed,
}

impl_static_error!(NamedHeaderTokenError,
    Self::Empty => "named-header token is empty",
    Self::TooLong => "named-header token exceeds the length limit",
    Self::InvalidByte => "named-header token contains an invalid byte",
    Self::AllocationFailed => "named-header token allocation failed",
);

/// Protected, unprefixed credential bytes. Providers own any stricter grammar.
pub struct NamedHeaderToken(SanitizedHeaderValue);

impl NamedHeaderToken {
    /// Copies a bounded, single visible-ASCII token from a borrowed source.
    /// Use inside protected storage's access callback; this cannot wipe the source.
    pub fn from_bytes(source: &[u8]) -> Result<Self, NamedHeaderTokenError> {
        if source.is_empty() {
            return Err(NamedHeaderTokenError::Empty);
        }
        if source.len() > MAX_NAMED_HEADER_TOKEN_BYTES {
            return Err(NamedHeaderTokenError::TooLong);
        }
        if !source
            .iter()
            .all(|byte| byte.is_ascii_graphic() && *byte != b',')
        {
            return Err(NamedHeaderTokenError::InvalidByte);
        }
        SanitizedHeaderValue::copy_from(source)
            .map(Self)
            .map_err(|()| NamedHeaderTokenError::AllocationFailed)
    }

    /// Clears the entire mutable source on success or failure.
    pub fn from_mut_bytes(source: &mut [u8]) -> Result<Self, NamedHeaderTokenError> {
        Self::from_secret_buffer(SecretBuffer::new(source))
    }

    /// Consumes a guard that clears the complete source on every return path.
    pub fn from_secret_buffer(source: SecretBuffer<'_>) -> Result<Self, NamedHeaderTokenError> {
        Self::from_bytes(source.as_slice())
    }
}

impl fmt::Debug for NamedHeaderToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NamedHeaderToken([redacted])")
    }
}

/// Failure binding a token to a provider-selected credential field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NamedHeaderCredentialError {
    /// The field is not an admitted extension credential name.
    InvalidName,
}

impl_static_error!(NamedHeaderCredentialError,
    Self::InvalidName => "named credential header was rejected",
);

struct State {
    name: HeaderName<'static>,
    scope: NamedHeaderCredentialScope,
    current: RwLock<NamedHeaderCredentialSnapshot>,
}

/// One immutable name and scope with a shared, rotatable token.
///
/// Clones share rotation, including across blocking and asynchronous clients.
/// This transport performs no credential acquisition, expiry checks, or retries.
#[derive(Clone)]
pub struct NamedHeaderCredential(Arc<State>);

impl NamedHeaderCredential {
    /// Binds a token to a trusted static extension name and exact scope.
    ///
    /// Names use nonempty ASCII alphanumeric segments separated by hyphens,
    /// starting with `X` and ending with `Token` or `Key`, ignoring case.
    /// The name must be selected by the provider, never by a request or response.
    pub fn new(
        name: &'static str,
        token: NamedHeaderToken,
        scope: NamedHeaderCredentialScope,
    ) -> Result<Self, NamedHeaderCredentialError> {
        let name = HeaderName::new(name).map_err(|_| NamedHeaderCredentialError::InvalidName)?;
        let mut segments = name.as_str().split('-');
        if !segments.next().is_some_and(|s| s.eq_ignore_ascii_case("x"))
            || !segments
                .next_back()
                .is_some_and(|s| s.eq_ignore_ascii_case("token") || s.eq_ignore_ascii_case("key"))
            || !segments.all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(NamedHeaderCredentialError::InvalidName);
        }
        Ok(Self(Arc::new(State {
            name,
            scope,
            current: RwLock::new(NamedHeaderCredentialSnapshot {
                generation: CredentialGeneration::INITIAL,
                token: Arc::new(token),
            }),
        })))
    }

    /// Returns the immutable field name for provider-side scheme verification.
    #[must_use]
    pub fn header_name(&self) -> HeaderName<'static> {
        self.0.name
    }

    /// Captures the current generation without exposing the token.
    pub fn snapshot(&self) -> Result<NamedHeaderCredentialSnapshot, CredentialStateError> {
        self.0
            .current
            .read()
            .map(|current| current.clone())
            .map_err(|_| CredentialStateError::Unavailable)
    }

    /// Atomically replaces only the token. Existing attempts retain their snapshot.
    pub fn rotate_token(
        &self,
        token: NamedHeaderToken,
    ) -> Result<CredentialGeneration, CredentialUpdateError> {
        let token = Arc::new(token);
        let mut current = self
            .0
            .current
            .write()
            .map_err(|_| CredentialUpdateError::StateUnavailable)?;
        let generation = current
            .generation
            .checked_next()
            .map_err(|_| CredentialUpdateError::GenerationExhausted)?;
        let retired = core::mem::replace(
            &mut *current,
            NamedHeaderCredentialSnapshot { generation, token },
        );
        drop(current);
        drop(retired);
        Ok(generation)
    }

    pub(crate) fn matches_endpoint(&self, endpoint: &HttpsEndpoint) -> bool {
        self.0.scope.matches_endpoint(endpoint)
    }

    pub(crate) fn for_request<'a>(
        &self,
        client: &impl BoundTransport,
        request: AuthenticatedRequest<'a, '_>,
        allow_insecure_loopback: bool,
    ) -> Result<NamedHeaderAttempt<'a>, AuthenticatedTransportFailure> {
        let endpoint = client.endpoint_identity().map_err(|_| {
            TransportFailure::not_sent(TransportError::AuthenticationEndpointMismatch)
        })?;
        validate_authentication(
            endpoint,
            &self.0.scope,
            request.policy(),
            allow_insecure_loopback,
        )
        .map_err(|error| TransportFailure::not_sent(map_authentication_error(error)))?;
        let fields = request.transport_request().headers().as_slice();
        if fields.len() >= MAX_REQUEST_HEADERS
            || fields
                .iter()
                .any(|h| conflicts(self.header_name(), h.name()))
        {
            return Err(TransportFailure::not_sent(TransportError::HeaderRejected));
        }
        let snapshot = self
            .snapshot()
            .map_err(|_| TransportFailure::not_sent(TransportError::CredentialStateUnavailable))?;
        Ok(NamedHeaderAttempt {
            name: self.header_name(),
            snapshot,
            request: request.transport_request(),
        })
    }
}

// Some gateways map both hyphens and underscores to underscores.
fn conflicts(name: HeaderName<'_>, supplied: HeaderName<'_>) -> bool {
    name.as_str().len() == supplied.as_str().len()
        && name
            .as_str()
            .bytes()
            .zip(supplied.as_str().bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b) || (a == b'-' && b == b'_'))
}

impl fmt::Debug for NamedHeaderCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NamedHeaderCredential([redacted])")
    }
}

/// Opaque snapshot. Retired bytes clear after the last snapshot or attempt drops.
#[derive(Clone)]
pub struct NamedHeaderCredentialSnapshot {
    generation: CredentialGeneration,
    token: Arc<NamedHeaderToken>,
}

impl NamedHeaderCredentialSnapshot {
    /// Returns this snapshot's fixed generation.
    #[must_use]
    pub const fn generation(&self) -> CredentialGeneration {
        self.generation
    }
}

impl fmt::Debug for NamedHeaderCredentialSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NamedHeaderCredentialSnapshot")
            .field("generation", &self.generation)
            .field("token", &"[redacted]")
            .finish()
    }
}

pub(crate) struct NamedHeaderAttempt<'a> {
    name: HeaderName<'static>,
    snapshot: NamedHeaderCredentialSnapshot,
    request: TransportRequest<'a>,
}

impl NamedHeaderAttempt<'_> {
    pub(crate) fn inject(&self) -> Result<NamedRequest<'_>, AuthenticatedTransportFailure> {
        let rejected = || TransportFailure::not_sent(TransportError::HeaderRejected);
        let value = core::str::from_utf8(self.snapshot.token.0.as_ref()).map_err(|_| rejected())?;
        let field = RequestHeader::sensitive(self.name.as_str(), value).map_err(|_| rejected())?;
        // Only descriptors are copied; the token stays in its protected allocation.
        let mut entries = [field; MAX_REQUEST_HEADERS];
        let original = self.request.headers().as_slice();
        entries
            .get_mut(..original.len())
            .ok_or_else(rejected)?
            .copy_from_slice(original);
        Ok(NamedRequest {
            request: self.request,
            entries,
        })
    }
}

pub(crate) struct NamedRequest<'a> {
    request: TransportRequest<'a>,
    entries: [RequestHeader<'a>; MAX_REQUEST_HEADERS],
}

impl NamedRequest<'_> {
    pub(crate) fn request(&self) -> Result<TransportRequest<'_>, AuthenticatedTransportFailure> {
        let rejected = || TransportFailure::not_sent(TransportError::HeaderRejected);
        let fields = self
            .entries
            .get(..=self.request.headers().as_slice().len())
            .ok_or_else(rejected)?;
        let headers = RequestHeaders::new(fields).map_err(|_| rejected())?;
        Ok(self.request.with_headers(headers))
    }
}
