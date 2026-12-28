use super::{Error, Source};
use alloc::string::String;
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous as http;
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking as http;
use http::{HttpsEndpoint, UserAgent};

/// Explicit total and connection budgets for built-in HTTPS adapters.
pub use http::RequestTimeouts;

impl Source<'_> {
    fn settings(self) -> Result<(HttpsEndpoint, UserAgent), Error> {
        let destination = self.destination();
        let mut base = String::new();
        let host = destination.identity().host();
        base.try_reserve_exact(host.len().saturating_add(8))
            .map_err(|_| Error::Limit)?;
        base.push_str("https://");
        base.push_str(host);
        let endpoint = HttpsEndpoint::new_with_policy(base.as_str(), destination.policy())
            .map_err(|_| Error::Binding)?;
        let agent = UserAgent::new(concat!("cloud-sdk-scaleway/", env!("CARGO_PKG_VERSION")))
            .map_err(|_| Error::Policy)?;
        Ok((endpoint, agent))
    }

    /// Build a reusable blocking raw and streaming adapter for this official
    /// HTTPS destination. No request or credential discovery occurs.
    #[cfg(feature = "blocking-rustls")]
    pub fn blocking_adapter(
        self,
        timeouts: RequestTimeouts,
    ) -> Result<cloud_sdk_reqwest::blocking::RawBlockingClient, Error> {
        use cloud_sdk_reqwest::blocking::RawBlockingClientBuilder;
        let (endpoint, agent) = self.settings()?;
        RawBlockingClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| Error::Transport)
    }

    /// Build a reusable asynchronous adapter for both Send and local calls.
    /// No request or credential discovery occurs.
    #[cfg(feature = "async-rustls")]
    pub fn async_adapter(
        self,
        timeouts: RequestTimeouts,
    ) -> Result<cloud_sdk_reqwest::asynchronous::RawAsyncClient, Error> {
        use cloud_sdk_reqwest::asynchronous::RawAsyncClientBuilder;
        let (endpoint, agent) = self.settings()?;
        RawAsyncClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| Error::Transport)
    }
}
