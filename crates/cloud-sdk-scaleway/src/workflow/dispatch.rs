use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
};
use cloud_sdk::operation::{
    CheckedResponseGuard, PermitAttempt, PermitClock, PermitExecutionError, PreparedExecutionError,
    PreparedRequest,
};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified, ResponseBuffer};
use core::future::Future;

use super::{Delivery, permit::Record};

mod observed;

/// Consumable inventory read. Costs and state changes cannot enter here.
#[must_use]
pub struct ReadRequest<'a>(pub(super) PreparedRequest<'a>);

impl<'a> ReadRequest<'a> {
    /// Executes one authenticated blocking read.
    pub fn execute_blocking<'b, T>(
        self,
        transport: &T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
    {
        self.0.execute_blocking(transport, body, headers)
    }

    /// Executes one Send-async read, clearing caller buffers even on unpolled drop.
    pub fn execute_async<'t, 'b, T>(
        self,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>>
    + Send
    + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        'a: 't,
        'b: 't,
    {
        drop(ResponseBuffer::new(body, 0, headers));
        async move { self.0.execute_async(transport, body, headers).await }
    }

    /// Executes one local read without requiring a Send future or Sync transport.
    pub fn execute_local_async<'t, 'b, T>(
        self,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PreparedExecutionError<T::Error>>> + 't
    where
        T: LocalAsyncAuthenticatedTransport + BoundTransport,
        'a: 't,
        'b: 't,
    {
        drop(ResponseBuffer::new(body, 0, headers));
        async move { self.0.execute_local_async(transport, body, headers).await }
    }
}

/// One reservation for the confirmed request. No raw send or manual
/// classification path. All three methods consume the attempt.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::workflow::Attempt;
/// fn replay(attempt: Attempt<'_, '_>) {
///     let _first = attempt;
///     let _second = attempt;
/// }
/// ```
#[must_use]
pub struct Attempt<'p, 'a> {
    pub(super) inner: PermitAttempt<'p, 'a, 'a>,
    pub(super) record: &'p mut Record,
}

impl<'p, 'a> Attempt<'p, 'a> {
    /// Rechecks the clock and exact destination, then performs one blocking send.
    pub fn execute_blocking<'b, T, C>(
        self,
        clock: &C,
        transport: &T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
    {
        finish(
            self.record,
            self.inner.execute_blocking(clock, transport, body, headers),
        )
    }

    /// Consumes the reservation synchronously. The clock is sampled when the
    /// Send future is polled; dropping it leaves delivery uncertain.
    pub fn execute_async<'t, 'b, T, C>(
        self,
        clock: &'t C,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>> + Send + 't
    where
        T: AsyncAuthenticatedTransport + BoundTransport + Sync,
        T::Error: DeliveryClassified,
        C: PermitClock + Sync + ?Sized,
        'a: 't,
        'p: 't,
        'b: 't,
    {
        let future = self.inner.execute_async(clock, transport, body, headers);
        async move { finish(self.record, future.await) }
    }

    /// Local-async equivalent for single-threaded transports and clocks.
    pub fn execute_local_async<'t, 'b, T, C>(
        self,
        clock: &'t C,
        transport: &'t T,
        body: &'b mut [u8],
        headers: &'b mut [u8],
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
            .execute_local_async(clock, transport, body, headers);
        async move { finish(self.record, future.await) }
    }
}

fn finish<'b, E: DeliveryClassified>(
    record: &mut Record,
    result: Result<CheckedResponseGuard<'b>, PermitExecutionError<E>>,
) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<E>> {
    match &result {
        Ok(_) => record.delivery = Delivery::Checked,
        Err(error) => {
            record.delivery = Delivery::Failed(error.execution().delivery_phase());
            record.disposition = Some(error.disposition());
        }
    }
    result
}
