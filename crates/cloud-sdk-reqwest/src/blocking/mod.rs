//! Hardened provider-neutral blocking transport implementation.

mod basic_client;
mod basic_config;
#[cfg(test)]
mod body;
mod client;
mod config;
mod events;
mod named_header;
mod raw;
pub use events::BlockingEventExchange;
mod runtime;
mod streaming;
mod transfer;
mod upload;
pub use crate::shared::RawUpload;
pub use streaming::BlockingStreamingResponse;

pub use crate::shared::{
    AuthenticatedTransportFailure, BasicCredential, BasicCredentialError, BasicCredentialScope,
    BasicCredentialScopeError, BasicPassword, BasicPasswordError, BasicUsername,
    BasicUsernameError, BearerCredential, BearerCredentialScope, BearerCredentialScopeError,
    BearerCredentialSnapshot, BearerRefreshHandoff, BearerToken, BearerTokenError, BuildError,
    CredentialStateError, CredentialUpdateError, CustomEndpointAcknowledgement, EndpointError,
    HttpsEndpoint, LinkLocalHttpEndpoint, MAX_BASIC_AUTHORIZATION_BYTES, MAX_BASIC_PASSWORD_BYTES,
    MAX_BASIC_USERNAME_BYTES, MAX_BEARER_TOKEN_BYTES, MAX_CONFIGURED_ENDPOINT_BYTES,
    MAX_RAW_REQUEST_BODY_BYTES, MAX_TIMEOUT_SECONDS, MAX_UPSTREAM_HTTP1_HEAD_BYTES,
    MAX_UPSTREAM_HTTP1_HEADERS, RawHttpError, RawTransportFailure, RefreshHandoffError,
    RequestTimeouts, TimeoutError, TokenRefreshError, TokenRotationError, TransportError,
    UserAgent, UserAgentError,
};
pub use crate::shared::{
    MAX_NAMED_HEADER_TOKEN_BYTES, NamedHeaderCredential, NamedHeaderCredentialError,
    NamedHeaderCredentialScope, NamedHeaderCredentialScopeError, NamedHeaderCredentialSnapshot,
    NamedHeaderToken, NamedHeaderTokenError,
};
pub use basic_client::BlockingBasicClient;
pub use basic_config::BlockingBasicClientBuilder;
pub use client::BlockingClient;
pub use config::{
    BlockingClientBuilder, RawBlockingClientBuilder, RawLinkLocalBlockingClientBuilder,
};
pub use named_header::{BlockingNamedHeaderClient, BlockingNamedHeaderClientBuilder};
pub use raw::RawBlockingClient;

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "blocking-rustls-webpki-roots"))]
mod webpki_roots_tests;
