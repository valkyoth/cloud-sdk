use super::{BlockingStreamingResponse, RawBlockingClient, runtime::Runtime};
use crate::shared::{EventExchange, RawHttpError, RawTransportFailure};
use cloud_sdk::transport::{
    BlockingAuthorizedRawHttpExecutor, BlockingRawHttpExecutor, EndpointIdentity, HeaderValue,
    RawResponsePolicy, ResponseWriter, TransportFailure, TransportRequest,
};

/// One authorized, non-replayable event POST using a private blocking runtime.
pub type BlockingEventExchange<'a> =
    EventExchange<'a, RawBlockingClient, BlockingStreamingResponse>;

impl RawBlockingClient {
    /// Start a fresh exchange for a JSON or multipart POST with exactly
    /// `Content-Type` and `Accept: text/event-stream`. No I/O until dispatch.
    pub fn events(&self) -> BlockingEventExchange<'_> {
        EventExchange::new(self)
    }
}

impl BlockingRawHttpExecutor for BlockingEventExchange<'_> {
    type Error = RawTransportFailure;
    fn execute(
        &self,
        _: TransportRequest<'_>,
        _: RawResponsePolicy<'_>,
        _: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.claim()?;
        Err(TransportFailure::not_sent(RawHttpError::RequestBuildFailed))
    }
}
impl BlockingAuthorizedRawHttpExecutor for BlockingEventExchange<'_> {
    fn execute_authorized(
        &self,
        expected: EndpointIdentity<'_>,
        authorization: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.claim()?;
        let runtime = Runtime::new()?;
        let mut attempt = response
            .begin_attempt()
            .map_err(|_| TransportFailure::not_sent(RawHttpError::ResponseAlreadyCommitted))?;
        let (completion, source) = runtime.block_on(self.client.inner.open_events(
            expected,
            authorization,
            request,
            policy,
            &mut attempt,
        ))??;
        let status = completion.status();
        attempt.commit_completion(completion).map_err(|_| {
            TransportFailure::response_started_with_status(
                status,
                RawHttpError::ResponseCommitFailed,
            )
        })?;
        if let Some(response) = source {
            self.publish(BlockingStreamingResponse { response, runtime })?;
        }
        Ok(())
    }
}
