use super::Error;
use crate::{
    endpoint::{Destination, GenerativePath},
    identity::ProjectId,
};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous as http;
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking as http;
use http::{HttpsEndpoint, UserAgent};

/// Explicit total and connection budgets for the built-in adapters.
pub use http::RequestTimeouts;

fn settings(
    project: ProjectId<'_>,
    path: GenerativePath,
) -> Result<(HttpsEndpoint, UserAgent), Error> {
    let dst = Destination::generative(project, path).map_err(|_| Error::Binding)?;
    let endpoint = HttpsEndpoint::new_with_policy("https://api.scaleway.ai", dst.policy())
        .map_err(|_| Error::Binding)?;
    let agent = UserAgent::new(concat!("cloud-sdk-scaleway/", env!("CARGO_PKG_VERSION")))
        .map_err(|_| Error::Transport)?;
    Ok((endpoint, agent))
}

/// Build a reusable client for the official AI origin. The credential
/// snapshot and exact project-path scope are checked again at dispatch.
#[cfg(feature = "blocking-rustls")]
pub fn blocking_adapter(
    project: ProjectId<'_>,
    path: GenerativePath,
    timeouts: RequestTimeouts,
) -> Result<cloud_sdk_reqwest::blocking::RawBlockingClient, Error> {
    use cloud_sdk_reqwest::blocking::RawBlockingClientBuilder;

    let (endpoint, agent) = settings(project, path)?;
    RawBlockingClientBuilder::new(endpoint, agent, timeouts)
        .build()
        .map_err(|_| Error::Transport)
}

/// Build the official AI client for Send or local futures. This does
/// not authorize a request, load credentials or run the Tokio runtime.
#[cfg(feature = "async-rustls")]
pub fn async_adapter(
    project: ProjectId<'_>,
    path: GenerativePath,
    timeouts: RequestTimeouts,
) -> Result<cloud_sdk_reqwest::asynchronous::RawAsyncClient, Error> {
    use cloud_sdk_reqwest::asynchronous::RawAsyncClientBuilder;

    let (endpoint, agent) = settings(project, path)?;
    RawAsyncClientBuilder::new(endpoint, agent, timeouts)
        .build()
        .map_err(|_| Error::Transport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Region;
    use cloud_sdk::transport::BoundTransport;
    use core::time::Duration;

    fn check(dst: Destination<'_>, other: Destination<'_>, client: impl BoundTransport) {
        assert_eq!(dst.identity().host(), "api.scaleway.ai");
        assert!(dst.verify_transport(&client).is_ok());
        assert!(other.verify_transport(&client).is_err());
    }

    #[test]
    fn native_ai_origin_is_fixed_without_connecting()
    -> Result<(), alloc::boxed::Box<dyn core::error::Error>> {
        let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
        let other = Destination::sqs(project, Region::FrPar)?;
        let timeouts = RequestTimeouts::new(Duration::from_secs(30), Duration::from_secs(5))?;
        for path in [GenerativePath::DefaultProject, GenerativePath::Project] {
            let dst = Destination::generative(project, path)?;
            #[cfg(feature = "blocking-rustls")]
            check(dst, other, blocking_adapter(project, path, timeouts)?);
            #[cfg(feature = "async-rustls")]
            check(dst, other, async_adapter(project, path, timeouts)?);
        }
        Ok(())
    }
}
