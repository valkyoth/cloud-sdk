use super::{ArchiveError, ArchiveReview};
use crate::control::RequestTimeouts;
use cloud_sdk::{buffer::encode_snapshot, transport::MAX_ENDPOINT_HOST_BYTES};
#[cfg(not(feature = "blocking-rustls"))]
use cloud_sdk_reqwest::asynchronous as http;
#[cfg(feature = "blocking-rustls")]
use cloud_sdk_reqwest::blocking as http;
use http::{HttpsEndpoint, UserAgent};

impl ArchiveReview<'_> {
    fn settings(&self) -> Result<(HttpsEndpoint, UserAgent), ArchiveError> {
        // Only the independent regional destination, never the signed URL.
        let mut bytes = [0; MAX_ENDPOINT_HOST_BYTES + 8];
        let n = encode_snapshot(
            self.destination.identity().host(),
            &mut bytes,
            ArchiveError::Limit,
            |host, writer| {
                writer.string("https://")?;
                writer.string(host)
            },
        )?;
        let base = bytes
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .ok_or(ArchiveError::Binding)?;
        let endpoint = HttpsEndpoint::new_with_policy(base, self.destination.policy())
            .map_err(|_| ArchiveError::Binding)?;
        let agent = UserAgent::new(concat!("cloud-sdk-scaleway/", env!("CARGO_PKG_VERSION")))
            .map_err(|_| ArchiveError::Transport)?;
        Ok((endpoint, agent))
    }

    /// Build a raw blocking adapter for this official S3 origin. No request
    /// occurs and no control credential or signed target enters the builder.
    #[cfg(feature = "blocking-rustls")]
    pub fn blocking_adapter(
        &self,
        timeouts: RequestTimeouts,
    ) -> Result<cloud_sdk_reqwest::blocking::RawBlockingClient, ArchiveError> {
        use cloud_sdk_reqwest::blocking::RawBlockingClientBuilder;
        let (endpoint, agent) = self.settings()?;
        RawBlockingClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| ArchiveError::Transport)
    }

    /// Build a raw adapter for Send and local async transfers without a
    /// request, signing credentials or an authentication header.
    #[cfg(feature = "async-rustls")]
    pub fn async_adapter(
        &self,
        timeouts: RequestTimeouts,
    ) -> Result<cloud_sdk_reqwest::asynchronous::RawAsyncClient, ArchiveError> {
        use cloud_sdk_reqwest::asynchronous::RawAsyncClientBuilder;
        let (endpoint, agent) = self.settings()?;
        RawAsyncClientBuilder::new(endpoint, agent, timeouts)
            .build()
            .map_err(|_| ArchiveError::Transport)
    }
}
