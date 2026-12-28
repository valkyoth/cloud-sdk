//! Error observation through the same consuming authorization boundary.

use core::future::Future;

use super::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, BoundTransport,
    CheckedResponseGuard, DeliveryClassified, LocalAsyncAuthenticatedTransport, PermitAttempt,
    PermitClock, PermitExecutionError, sanitize_bytes,
};
use crate::operation::PreparedExecutionError;
use crate::transport::{ResponseBuffer, TransportResponse};

impl<'permit, 'request, 'fingerprint> PermitAttempt<'permit, 'request, 'fingerprint> {
    /// Performs one exact authorized send. As with
    /// [`PreparedRequest::execute_blocking_observed`](crate::operation::PreparedRequest::execute_blocking_observed),
    /// a bounded provider error may be inspected but cannot be accepted.
    /// The original failure and permit disposition are returned unchanged.
    pub fn execute_blocking_observed<'buffer, T, C>(
        mut self,
        clock: &C,
        transport: &T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>),
    ) -> Result<CheckedResponseGuard<'buffer>, PermitExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        self.ensure_fresh(clock.now(), body, headers)?;
        let response = self.subject.prepared().send_blocking_authorized(
            transport,
            Some(self.subject.endpoint()),
            body,
            headers,
        );
        self.finish_observed(response, observe)
    }

    /// Send-async equivalent of [`Self::execute_blocking_observed`]. Dropping
    /// the future before completion leaves the attempt uncertain.
    pub fn execute_async_observed<'t, 'buffer, T, C>(
        mut self,
        clock: &'t C,
        transport: &'t T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>) + Send + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'buffer>, PermitExecutionError<T::Error>>>
    + Send
    + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        T::Error: DeliveryClassified,
        C: PermitClock + Sync + ?Sized,
        'request: 't,
        'permit: 't,
        'buffer: 't,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        async move {
            self.ensure_fresh(clock.now(), body, headers)?;
            let response = self
                .subject
                .prepared()
                .send_async_authorized(transport, Some(self.subject.endpoint()), body, headers)
                .await;
            self.finish_observed(response, observe)
        }
    }

    /// Local-async equivalent of [`Self::execute_blocking_observed`] for
    /// caller-owned local clocks, transports and observers.
    pub fn execute_local_async_observed<'t, 'buffer, T, C>(
        mut self,
        clock: &'t C,
        transport: &'t T,
        body: &'buffer mut [u8],
        headers: &'buffer mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>) + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'buffer>, PermitExecutionError<T::Error>>> + 't
    where
        T: LocalAsyncAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
        'request: 't,
        'permit: 't,
        'buffer: 't,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        async move {
            self.ensure_fresh(clock.now(), body, headers)?;
            let response = self
                .subject
                .prepared()
                .send_local_async_authorized(
                    transport,
                    Some(self.subject.endpoint()),
                    body,
                    headers,
                )
                .await;
            self.finish_observed(response, observe)
        }
    }

    fn finish_observed<'buffer, E: DeliveryClassified>(
        &mut self,
        response: Result<ResponseBuffer<'buffer>, PreparedExecutionError<E>>,
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'buffer>),
    ) -> Result<CheckedResponseGuard<'buffer>, PermitExecutionError<E>> {
        let result = response.and_then(|buffer| {
            self.subject
                .prepared()
                .validate_observed_response(buffer, observe)
        });
        self.finish_result(result)
    }
}
