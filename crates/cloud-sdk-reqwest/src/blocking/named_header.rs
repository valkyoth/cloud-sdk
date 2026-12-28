use cloud_sdk::authentication::{AuthenticatedRequest, BlockingAuthenticatedTransport};
use cloud_sdk::transport::{
    BlockingRawHttpExecutor, BoundTransport, EndpointIdentity, EndpointIdentityError,
    ResponseStorageSanitizer, ResponseWriter,
};

use super::config::configured_raw_client;
use super::{
    AuthenticatedTransportFailure, BuildError, HttpsEndpoint, NamedHeaderCredential,
    RawBlockingClient, RequestTimeouts, TransportError, UserAgent,
};

/// Builder for a scoped blocking named-header client.
///
/// ```no_run
/// use cloud_sdk::{ProviderId, ServiceId};
/// use cloud_sdk_reqwest::blocking::{
///     BlockingNamedHeaderClient, BlockingNamedHeaderClientBuilder, HttpsEndpoint,
///     NamedHeaderCredential, NamedHeaderCredentialScope, NamedHeaderToken,
///     RequestTimeouts, UserAgent,
/// };
///
/// fn client(
///     endpoint: HttpsEndpoint, provider: ProviderId, service: ServiceId,
///     source: &mut [u8], agent: UserAgent, timeouts: RequestTimeouts,
/// ) -> Result<BlockingNamedHeaderClient, Box<dyn std::error::Error>> {
///     let token = NamedHeaderToken::from_mut_bytes(source)?;
///     let scope = NamedHeaderCredentialScope::new(provider, service, endpoint.clone());
///     let credential = NamedHeaderCredential::new("X-Api-Key", token, scope)?;
///     Ok(BlockingNamedHeaderClientBuilder::new(endpoint, credential, agent, timeouts).build()?)
/// }
/// ```
#[derive(Debug)]
pub struct BlockingNamedHeaderClientBuilder {
    endpoint: HttpsEndpoint,
    credential: NamedHeaderCredential,
    user_agent: UserAgent,
    timeouts: RequestTimeouts,
}

impl BlockingNamedHeaderClientBuilder {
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
    pub fn build(self) -> Result<BlockingNamedHeaderClient, BuildError> {
        self.build_inner(true)
    }

    #[cfg(test)]
    pub(crate) fn build_for_loopback(self) -> Result<BlockingNamedHeaderClient, BuildError> {
        self.build_inner(false)
    }

    fn build_inner(self, https_only: bool) -> Result<BlockingNamedHeaderClient, BuildError> {
        if !self.credential.matches_endpoint(&self.endpoint) {
            return Err(BuildError::CredentialEndpointMismatch);
        }
        let client = configured_raw_client(
            self.endpoint,
            &self.user_agent,
            super::config::ClientSettings {
                timeouts: self.timeouts,
            },
            https_only,
        )?;
        Ok(BlockingNamedHeaderClient {
            client,
            credential: self.credential,
            allow_insecure_loopback: !https_only,
        })
    }
}

/// Blocking authenticated transport injecting one sensitive extension field.
/// Clones share rotation. No Authorization prefix, redirects, or retries.
#[derive(Clone, Debug)]
pub struct BlockingNamedHeaderClient {
    client: RawBlockingClient,
    credential: NamedHeaderCredential,
    allow_insecure_loopback: bool,
}

impl BlockingNamedHeaderClient {
    /// Returns the shared credential for field verification, snapshots, or rotation.
    #[must_use]
    pub const fn credential(&self) -> &NamedHeaderCredential {
        &self.credential
    }
}

impl BlockingAuthenticatedTransport for BlockingNamedHeaderClient {
    type Error = AuthenticatedTransportFailure;

    fn send_authenticated(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        let attempt =
            self.credential
                .for_request(&self.client, request, self.allow_insecure_loopback)?;
        let injected = attempt.inject()?;
        self.client
            .execute(injected.request()?, request.response_policy(), response)
            .map_err(|failure| failure.map(TransportError::RawHttp))
    }
}

impl BoundTransport for BlockingNamedHeaderClient {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.client.endpoint_identity()
    }
}

impl ResponseStorageSanitizer for BlockingNamedHeaderClient {
    fn sanitize_response_storage(&self, storage: &mut [u8]) {
        self.client.sanitize_response_storage(storage);
    }
}
