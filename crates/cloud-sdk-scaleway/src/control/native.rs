use super::ControlClient;
use crate::SCALEWAY_PROVIDER_ID;
use crate::credentials::XAuthToken;
use crate::endpoint::{ControlPlane, Destination};
use crate::identity::AccountScope;
use cloud_sdk::authentication::{CredentialGeneration, MAX_SCOPE_VALUE_BYTES, ScopeRequirement};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous as http;
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking as http;
use core::fmt;
pub use http::RequestTimeouts;
use http::{
    HttpsEndpoint, NamedHeaderCredential, NamedHeaderCredentialScope, NamedHeaderToken, UserAgent,
};

/// A payload-free adapter construction or rotation error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdapterError {
    /// The official destination or account binding could not be established.
    Binding,
    /// The adapter rejected the credential material or rotation.
    Credential,
    /// The HTTP client could not be initialized.
    Transport,
}

impl fmt::Display for AdapterError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Binding => "Scaleway adapter scope rejected",
            Self::Credential => "Scaleway API key rejected",
            Self::Transport => "Scaleway HTTP transport initialization failed",
        })
    }
}
impl core::error::Error for AdapterError {}

fn protected(token: XAuthToken) -> Result<NamedHeaderToken, AdapterError> {
    token
        .with_token(NamedHeaderToken::from_bytes)
        .map_err(|_| AdapterError::Credential)
}

fn settings(
    destination: Destination<'_>,
    token: XAuthToken,
) -> Result<(HttpsEndpoint, NamedHeaderCredential, UserAgent), AdapterError> {
    let endpoint = HttpsEndpoint::new_with_policy("https://api.scaleway.com", destination.policy())
        .map_err(|_| AdapterError::Binding)?;
    let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
    let binding = destination
        .authentication(&mut scratch)
        .map_err(|_| AdapterError::Binding)?;
    let ScopeRequirement::Required(audience) = binding.policy().audience_requirement() else {
        return Err(AdapterError::Binding);
    };
    let mut scope = NamedHeaderCredentialScope::new(
        SCALEWAY_PROVIDER_ID,
        destination.service(),
        endpoint.clone(),
    )
    .try_with_audience(audience.as_str())
    .map_err(|_| AdapterError::Binding)?;
    if let Some(org) = destination.account().organization() {
        scope = scope
            .try_with_account(org.as_str())
            .map_err(|_| AdapterError::Binding)?;
    }
    if let Some(project) = destination.account().project() {
        scope = scope
            .try_with_tenant(project.as_str())
            .map_err(|_| AdapterError::Binding)?;
    }
    let credential = NamedHeaderCredential::new("X-Auth-Token", protected(token)?, scope)
        .map_err(|_| AdapterError::Credential)?;
    let agent = UserAgent::new(concat!("cloud-sdk-scaleway/", env!("CARGO_PKG_VERSION")))
        .map_err(|_| AdapterError::Transport)?;
    Ok((endpoint, credential, agent))
}

macro_rules! official {
    ($module:ident, $client:ident, $builder:ident, $method:ident) => {
        impl<'a> ControlClient<'a, cloud_sdk_reqwest::$module::$client> {
            /// Binds a protected token to the official API, service, version,
            /// location and account. The supplied token is consumed, not logged.
            /// This constructor does not make an HTTP request.
            pub fn $method(
                route: ControlPlane,
                account: AccountScope<'a>,
                token: XAuthToken,
                timeouts: RequestTimeouts,
            ) -> Result<Self, AdapterError> {
                let destination =
                    Destination::control(route, account).map_err(|_| AdapterError::Binding)?;
                let (endpoint, credential, agent) = settings(destination, token)?;
                let transport = cloud_sdk_reqwest::$module::$builder::new(
                    endpoint, credential, agent, timeouts,
                )
                .build()
                .map_err(|_| AdapterError::Transport)?;
                Self::with_trusted_transport(route, account, transport)
                    .map_err(|_| AdapterError::Binding)
            }

            /// Replaces this handle's token for all future dispatches, including
            /// clones. Admitted in-flight operations keep the old generation.
            pub fn rotate_token(
                &self,
                replacement: XAuthToken,
            ) -> Result<CredentialGeneration, AdapterError> {
                self.transport
                    .credential()
                    .rotate_token(protected(replacement)?)
                    .map_err(|_| AdapterError::Credential)
            }
        }
    };
}

#[cfg(feature = "blocking-rustls")]
official!(
    blocking,
    BlockingNamedHeaderClient,
    BlockingNamedHeaderClientBuilder,
    blocking
);
#[cfg(feature = "async-rustls")]
official!(
    asynchronous,
    AsyncNamedHeaderClient,
    AsyncNamedHeaderClientBuilder,
    asynchronous
);
