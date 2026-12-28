use cloud_sdk::authentication::{AsyncAuthenticatedTransport, AuthenticatedRequest};
use cloud_sdk::transport::{
    AsyncResponseStaging, BoundTransport, EndpointIdentity, EndpointIdentityError,
    ResponseCompletion, ResponseStorageSanitizer,
};

use super::config::configured_raw_client;
use super::{
    AuthenticatedTransportFailure, BuildError, HttpsEndpoint, NamedHeaderCredential,
    RawAsyncClient, RequestTimeouts, TransportError, UserAgent,
};

/// Builder for a scoped asynchronous named-header client.
#[derive(Debug)]
pub struct AsyncNamedHeaderClientBuilder {
    endpoint: HttpsEndpoint,
    credential: NamedHeaderCredential,
    user_agent: UserAgent,
    timeouts: RequestTimeouts,
}

impl AsyncNamedHeaderClientBuilder {
    /// Requires an explicit destination, scoped credential and transport limits.
    #[must_use]
    pub const fn new(
        endpoint: HttpsEndpoint,
        credential: NamedHeaderCredential,
        user_agent: UserAgent,
        timeouts: RequestTimeouts,
    ) -> Self {
        Self {
            endpoint,
            credential,
            user_agent,
            timeouts,
        }
    }

    /// Builds an HTTPS-only client. The credential must match the exact endpoint.
    pub fn build(self) -> Result<AsyncNamedHeaderClient, BuildError> {
        self.build_inner(true)
    }

    #[cfg(test)]
    pub(crate) fn build_for_loopback(self) -> Result<AsyncNamedHeaderClient, BuildError> {
        self.build_inner(false)
    }

    fn build_inner(self, https_only: bool) -> Result<AsyncNamedHeaderClient, BuildError> {
        if !self.credential.matches_endpoint(&self.endpoint) {
            return Err(BuildError::CredentialEndpointMismatch);
        }
        let client =
            configured_raw_client(self.endpoint, &self.user_agent, self.timeouts, https_only)?;
        Ok(AsyncNamedHeaderClient {
            client,
            credential: self.credential,
            allow_insecure_loopback: !https_only,
        })
    }
}

/// Async authenticated transport injecting one sensitive extension field.
/// Clones share rotation. No Authorization prefix, redirects, or retries.
/// Both Send and local execution require an active Tokio runtime.
#[derive(Clone, Debug)]
pub struct AsyncNamedHeaderClient {
    client: RawAsyncClient,
    credential: NamedHeaderCredential,
    allow_insecure_loopback: bool,
}

impl AsyncNamedHeaderClient {
    /// Returns the shared credential for field verification, snapshots, or rotation.
    #[must_use]
    pub const fn credential(&self) -> &NamedHeaderCredential {
        &self.credential
    }
}

impl AsyncAuthenticatedTransport for AsyncNamedHeaderClient {
    type Error = AuthenticatedTransportFailure;

    async fn send_authenticated<'transport, 'request, 'policy, 'writer, 'buffer>(
        &'transport self,
        request: AuthenticatedRequest<'request, 'policy>,
        mut response: AsyncResponseStaging<'writer, 'buffer>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        'transport: 'writer,
        'request: 'writer,
        'policy: 'writer,
        'buffer: 'writer,
    {
        let attempt =
            self.credential
                .for_request(&self.client, request, self.allow_insecure_loopback)?;
        let injected = attempt.inject()?;
        self.client
            .inner
            .execute(
                injected.request()?,
                request.response_policy(),
                &mut response,
            )
            .await
            .map_err(|failure| failure.map(TransportError::RawHttp))
    }
}

impl BoundTransport for AsyncNamedHeaderClient {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.client.endpoint_identity()
    }
}

impl ResponseStorageSanitizer for AsyncNamedHeaderClient {
    fn sanitize_response_storage(&self, storage: &mut [u8]) {
        self.client.sanitize_response_storage(storage);
    }
}
