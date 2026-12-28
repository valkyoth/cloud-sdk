use super::{RawAsyncClient, StreamingResponse};
use crate::shared::{EventExchange, RawHttpError, RawTransportFailure};
use cloud_sdk::transport::{
    AsyncAuthorizedRawHttpExecutor, AsyncRawHttpExecutor, AsyncResponseStaging, EndpointIdentity,
    HeaderValue, RawResponsePolicy, ResponseCompletion, TransportFailure, TransportRequest,
};

/// One authorized, non-replayable event POST for Send or local async use.
pub type AsyncEventExchange<'a> = EventExchange<'a, RawAsyncClient, StreamingResponse>;

impl RawAsyncClient {
    /// Reserve a fresh exchange for an authorized POST with exactly
    /// `Content-Type` and `Accept: text/event-stream`. No I/O until dispatch.
    pub fn events(&self) -> AsyncEventExchange<'_> {
        EventExchange::new(self)
    }
}

impl AsyncRawHttpExecutor for AsyncEventExchange<'_> {
    type Error = RawTransportFailure;
    async fn execute<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        _: TransportRequest<'r>,
        _: RawResponsePolicy<'p>,
        _: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.claim()?;
        Err(TransportFailure::not_sent(RawHttpError::RequestBuildFailed))
    }
}
impl AsyncAuthorizedRawHttpExecutor for AsyncEventExchange<'_> {
    async fn execute_authorized<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        expected: EndpointIdentity<'r>,
        authorization: HeaderValue<'r>,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        mut response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.claim()?;
        let (completion, source) = self
            .client
            .inner
            .open_events(expected, authorization, request, policy, &mut response)
            .await?;
        if let Some(source) = source {
            self.publish(source)?;
        }
        Ok(completion)
    }
}
