//! Forward only the checked error observer; retain workflow delivery tracking.

use super::{
    AsyncAuthenticatedTransport, Attempt, BlockingAuthenticatedTransport, BoundTransport,
    CheckedResponseGuard, DeliveryClassified, Future, LocalAsyncAuthenticatedTransport,
    PermitClock, PermitExecutionError, PreparedExecutionError, ReadRequest, ResponseBuffer, finish,
};
use cloud_sdk::transport::TransportResponse;

#[cfg(test)]
mod tests;

impl<'a> ReadRequest<'a> {
    /// Performs a checked read, observing only admitted 4xx/5xx failures.
    pub fn execute_blocking_observed<'b, T>(
        self,
        transport: &T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>),
    ) -> Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
    {
        self.0
            .execute_blocking_observed(transport, body, headers, observe)
    }

    /// Send-async read with a synchronous provider error observer.
    pub fn execute_async_observed<'t, 'b, T>(
        self,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>) + Send + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>>
    + Send
    + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        'a: 't,
        'b: 't,
    {
        drop(ResponseBuffer::new(body, 0, headers));
        async move {
            self.0
                .execute_async_observed(transport, body, headers, observe)
                .await
        }
    }

    /// Local-async read with a local provider error observer.
    pub fn execute_local_async_observed<'t, 'b, T>(
        self,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>) + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>> + 't
    where
        T: LocalAsyncAuthenticatedTransport + BoundTransport,
        'a: 't,
        'b: 't,
    {
        drop(ResponseBuffer::new(body, 0, headers));
        async move {
            self.0
                .execute_local_async_observed(transport, body, headers, observe)
                .await
        }
    }
}

impl<'p, 'a> Attempt<'p, 'a> {
    /// Consumes the exact reservation, allowing an admitted provider error
    /// to be decoded without changing the permit's delivery disposition.
    pub fn execute_blocking_observed<'b, T, C>(
        self,
        clock: &C,
        transport: &T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>),
    ) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
    {
        let response = self
            .inner
            .execute_blocking_observed(clock, transport, body, headers, observe);
        finish(self.record, response)
    }

    /// Send-async permitted execution with a synchronous provider error observer.
    pub fn execute_async_observed<'t, 'b, T, C>(
        self,
        clock: &'t C,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>) + Send + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>> + Send + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        T::Error: DeliveryClassified,
        C: PermitClock + Sync + ?Sized,
        'a: 't,
        'p: 't,
        'b: 't,
    {
        let future = self
            .inner
            .execute_async_observed(clock, transport, body, headers, observe);
        async move { finish(self.record, future.await) }
    }

    /// Local-async permitted execution with a local provider error observer.
    pub fn execute_local_async_observed<'t, 'b, T, C>(
        self,
        clock: &'t C,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
        observe: impl for<'r> FnOnce(TransportResponse<'r, 'b>) + 't,
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>> + 't
    where
        T: LocalAsyncAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
        'a: 't,
        'p: 't,
        'b: 't,
    {
        let future = self
            .inner
            .execute_local_async_observed(clock, transport, body, headers, observe);
        async move { finish(self.record, future.await) }
    }
}
