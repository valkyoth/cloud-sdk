use super::{Budget, Error, Observation, Prepared, Response, Scratch, Session};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous::{HttpsEndpoint, RequestTimeouts, UserAgent};
#[cfg(feature = "async-rustls")]
use cloud_sdk_reqwest::asynchronous::{RawAsyncClient, RawAsyncClientBuilder};
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking::{HttpsEndpoint, RequestTimeouts, UserAgent};
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking::{RawBlockingClient, RawBlockingClientBuilder};
use core::time::Duration;

/// Official credential-free HTTPS executor paired with a protected Cockpit
/// session. Only provider-defined operations can be submitted. No URL setter.
pub struct Native<'a, T> {
    session: Session<'a>,
    client: T,
}

impl<'a, T> Native<'a, T> {
    /// Access the nonce and delivery history without exposing a raw executor.
    #[must_use]
    pub const fn session(&self) -> &Session<'a> {
        &self.session
    }

    /// Confirm independent reconciliation of one uncertain attempt.
    pub fn reconcile(
        &mut self,
        action: super::Action,
        nonce: u64,
        resolution: crate::workflow::Resolution,
    ) -> Result<(), Error> {
        self.session.reconcile(action, nonce, resolution)
    }

    /// Retire the transport while preserving the original session and history.
    #[must_use]
    pub fn into_session(mut self) -> Session<'a> {
        self.session.native_timeout = None;
        self.session
    }
}

impl<'a> Session<'a> {
    fn settings(
        &self,
        total: u16,
        connect: u16,
    ) -> Result<(HttpsEndpoint, UserAgent, RequestTimeouts), Error> {
        if self.source.kind() == crate::endpoint::CockpitKind::Logs && total > 60 {
            return Err(Error::Deadline);
        }
        let mut host = [0; 253];
        let destination = self.source.destination(&mut host)?;
        let mut url = alloc::string::String::new();
        url.try_reserve_exact(261).map_err(|_| Error::Allocation)?;
        url.push_str("https://");
        url.push_str(destination.identity().host());
        let endpoint =
            HttpsEndpoint::new_with_policy(&url, destination.policy()).map_err(|_| Error::Scope)?;
        let agent = UserAgent::new(concat!("cloud-sdk-scaleway/", env!("CARGO_PKG_VERSION")))
            .map_err(|_| Error::Invalid)?;
        let timeouts = RequestTimeouts::new(
            Duration::from_secs(total.into()),
            Duration::from_secs(connect.into()),
        )
        .map_err(|_| Error::Deadline)?;
        Ok((endpoint, agent, timeouts))
    }

    /// Construct a reusable official blocking transport. Timeouts are seconds;
    /// each submitted budget must specify this exact total timeout.
    #[cfg(feature = "blocking-rustls")]
    pub fn blocking_rustls(
        mut self,
        total: u16,
        connect: u16,
    ) -> Result<Native<'a, RawBlockingClient>, Error> {
        let (endpoint, agent, timeouts) = self.settings(total, connect)?;
        let client = RawBlockingClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| Error::Transport)?;
        self.native_timeout = Some(total);
        Ok(Native {
            client,
            session: self,
        })
    }

    /// Construct a reusable official Send/local-async transport. Timeouts are
    /// seconds; each submitted budget must specify this exact total timeout.
    #[cfg(feature = "async-rustls")]
    pub fn async_rustls(
        mut self,
        total: u16,
        connect: u16,
    ) -> Result<Native<'a, RawAsyncClient>, Error> {
        let (endpoint, agent, timeouts) = self.settings(total, connect)?;
        let client = RawAsyncClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| Error::Transport)?;
        self.native_timeout = Some(total);
        Ok(Native {
            client,
            session: self,
        })
    }
}

#[cfg(feature = "blocking-rustls")]
impl Native<'_, RawBlockingClient> {
    /// Execute exactly one protected operation on the bound blocking transport.
    pub fn submit_blocking(
        &mut self,
        query: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> Result<Response, Error> {
        self.session
            .submit_blocking(&self.client, query, nonce, budget, clock, scratch)
    }
}

#[cfg(feature = "async-rustls")]
impl Native<'_, RawAsyncClient> {
    /// Execute once on the bound Send-async transport.
    pub fn submit_async(
        &mut self,
        query: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation + Send + Sync,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Response, Error>> + Send {
        self.session
            .submit_async(&self.client, query, nonce, budget, clock, scratch)
    }

    /// Execute once on the bound async transport with a local probe.
    pub fn submit_local_async(
        &mut self,
        query: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Response, Error>> {
        self.session
            .submit_local_async(&self.client, query, nonce, budget, clock, scratch)
    }
}
