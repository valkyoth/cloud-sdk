use super::{Error, Repository, target::Target};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous as http;
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking as http;
use http::{HttpsEndpoint, UserAgent};

/// Explicit total and connection budgets for built-in HTTPS adapters.
pub use http::RequestTimeouts;

impl Repository<'_> {
    fn settings(self) -> Result<(HttpsEndpoint, UserAgent), Error> {
        let destination = self.destination();
        let base = Target::build(format_args!("https://{}", destination.identity().host()))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        identity::{ProjectId, Region},
        registry::{
            Client,
            tests::{PROJECT, valid},
        },
    };
    use core::time::Duration;

    #[test]
    fn native_adapters_bind_every_official_region_without_dispatch() {
        let timeouts = valid(RequestTimeouts::new(
            Duration::from_secs(10),
            Duration::from_secs(2),
        ));
        for region in [Region::FrPar, Region::NlAms, Region::PlWaw, Region::ItMil] {
            let repo = valid(Repository::new(
                valid(ProjectId::new(PROJECT)),
                region,
                "team/app",
            ));
            #[cfg(feature = "blocking-rustls")]
            valid(Client::new(repo, &valid(repo.blocking_adapter(timeouts))));
            #[cfg(feature = "async-rustls")]
            valid(Client::new(repo, &valid(repo.async_adapter(timeouts))));
        }
    }
}
