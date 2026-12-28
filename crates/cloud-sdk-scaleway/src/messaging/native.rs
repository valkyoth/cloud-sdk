use super::{Budget, Error, Observation, Operation, Prepared, Response, Scratch, Session, render};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous::{HttpsEndpoint, RequestTimeouts, UserAgent};
#[cfg(feature = "async-rustls")]
use cloud_sdk_reqwest::asynchronous::{RawAsyncClient, RawAsyncClientBuilder};
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking::{HttpsEndpoint, RequestTimeouts, UserAgent};
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking::{RawBlockingClient, RawBlockingClientBuilder};
use core::time::Duration;

/// Official credential-free HTTPS executor paired with a protected messaging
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
    pub fn acknowledge_reconciliation(
        &mut self,
        action: super::Action,
        nonce: u64,
        resolution: crate::workflow::Resolution,
    ) -> Result<(), Error> {
        self.session
            .acknowledge_reconciliation(action, nonce, resolution)
    }

    /// Retire the transport while preserving the original session and history.
    #[must_use]
    pub fn into_session(mut self) -> Session<'a> {
        self.session.transport_timeout = None;
        self.session
    }
}

impl<'a> Session<'a> {
    fn settings(
        &self,
        total: u16,
        connect: u16,
    ) -> Result<(HttpsEndpoint, UserAgent, RequestTimeouts), Error> {
        let destination = self.scope.destination(self.service)?;
        let url = render(
            format_args!("https://{}", destination.identity().host()),
            128,
        )?;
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
        self.transport_timeout = Some(total);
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
        self.transport_timeout = Some(total);
        Ok(Native {
            client,
            session: self,
        })
    }
}

#[cfg(feature = "blocking-rustls")]
impl Native<'_, RawBlockingClient> {
    /// Execute exactly one signed operation on the bound blocking transport.
    pub fn submit_blocking<T: Operation>(
        &mut self,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> Result<Response<T::Output>, Error> {
        self.session
            .submit_blocking(&self.client, query, nonce, budget, clock, scratch)
    }
}

#[cfg(feature = "async-rustls")]
impl Native<'_, RawAsyncClient> {
    /// Execute once on the bound Send-async transport.
    pub fn submit_async<T: Operation + Send + Sync>(
        &mut self,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation + Send + Sync,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Response<T::Output>, Error>> + Send {
        self.session
            .submit_async(&self.client, query, nonce, budget, clock, scratch)
    }

    /// Execute once on the bound async transport with a local probe.
    pub fn submit_local_async<T: Operation>(
        &mut self,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Response<T::Output>, Error>> {
        self.session
            .submit_local_async(&self.client, query, nonce, budget, clock, scratch)
    }
}
