use super::access::{Attempt, dispatch_async};
use core::{fmt, future::Future};

use cloud_sdk::{
    authentication::MAX_SCOPE_VALUE_BYTES,
    transport::{
        AsyncStreamSink, AsyncTransferExecutor, BlockingStreamSink, BlockingTransferExecutor,
        BoundTransport, DeliveryClassified, DeliveryPhase, DownloadFailure, LocalAsyncStreamSink,
        LocalTransferExecutor, PreparedTransfer, StatusCode, StreamCompletion, StreamOutcome,
        StreamPartialState, TransferAuthorization,
    },
};
use cloud_sdk_sanitization::SecretBuffer;

use super::{Access, Download, Error, SinkError};

/// A pre-dispatch failure or a delivery-classified neutral transfer failure.
pub enum DownloadError<H, D> {
    /// Scope, input or policy rejected before the adapter was invoked.
    Admission(Error),
    /// HTTP, stream, verification or transactional sink failure.
    Transfer(DownloadFailure<H, SinkError<D>>),
}

impl<H, D> DeliveryClassified for DownloadError<H, D> {
    fn delivery_phase(&self) -> DeliveryPhase {
        match self {
            Self::Admission(_) => DeliveryPhase::NotSent,
            Self::Transfer(error) => error.delivery_phase(),
        }
    }

    fn observed_status(&self) -> Option<StatusCode> {
        match self {
            Self::Admission(_) => None,
            Self::Transfer(error) => error.observed_status(),
        }
    }
}

impl<H, D> fmt::Debug for DownloadError<H, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(e) => e.fmt(f),
            Self::Transfer(e) => e.fmt(f),
        }
    }
}

impl<H, D> fmt::Display for DownloadError<H, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(e) => e.fmt(f),
            Self::Transfer(e) => e.fmt(f),
        }
    }
}

impl<H, D> core::error::Error for DownloadError<H, D> {}

// Cover admission failure and cancellation before the executor is even polled.
// After handoff the neutral executor commits or aborts the verified sink;
// its terminal flag prevents a second notification from this guard.
struct Pending<'a, S> {
    sink: S,
    abort: fn(&mut S, StreamPartialState),
    scratch: SecretBuffer<'a>,
    outcome: &'a mut StreamOutcome,
}

impl<'a, S> Pending<'a, S> {
    fn new(
        sink: S,
        abort: fn(&mut S, StreamPartialState),
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Self {
        *outcome = StreamOutcome::new();
        Self {
            sink,
            abort,
            scratch: SecretBuffer::new(scratch),
            outcome,
        }
    }
}

impl<S> Drop for Pending<'_, S> {
    fn drop(&mut self) {
        (self.abort)(&mut self.sink, StreamPartialState::Clean);
    }
}

impl Download<'_> {
    fn prepare<'r>(
        &'r self,
        transport: &(impl BoundTransport + ?Sized),
        access: &'r mut Attempt<'_, '_>,
        scratch: &[u8],
    ) -> Result<PreparedTransfer<'r>, Error> {
        if scratch.is_empty() {
            return Err(Error::Limit);
        }
        let request = self.request(transport)?;
        let destination = self.repository().destination();
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let binding = destination
            .authentication(&mut audience)
            .map_err(|_| Error::Binding)?;
        let field = access
            .resolve(
                self.repository(),
                super::Operation::GetBlob,
                binding.policy(),
            )?
            .ok_or(Error::Binding)?;
        PreparedTransfer::new(
            destination.identity(),
            request,
            TransferAuthorization::Authorization(field),
            self.policy(),
        )
        .map_err(|_| Error::Policy)
    }

    /// Download into a transactional blocking sink. The neutral transfer
    /// executor requires a registry login; anonymous access is rejected.
    pub fn execute_blocking<T: BlockingTransferExecutor + ?Sized, D: BlockingStreamSink>(
        &self,
        transport: &T,
        access: Access<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadError<T::Error, D::Error>> {
        let mut pending =
            Pending::new(self.sink(sink), BlockingStreamSink::abort, scratch, outcome);
        access.dispatch(|login| {
            let transfer = self
                .prepare(transport, login, pending.scratch.as_slice())
                .map_err(DownloadError::Admission)?;
            transport
                .download_prepared(
                    transfer,
                    &mut pending.sink,
                    pending.scratch.as_mut_slice(),
                    pending.outcome,
                )
                .map_err(DownloadError::Transfer)
        })
    }

    /// Download into a transactional Send-async sink. Cancellation aborts
    /// tentative output even before the first poll. Requires a registry login.
    pub fn execute_async<'a, T, D>(
        &'a self,
        transport: &'a T,
        access: Access<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, DownloadError<T::Error, D::Error>>> + Send + 'a
    where
        T: AsyncTransferExecutor + ?Sized,
        D: AsyncStreamSink + Send,
    {
        let mut pending = Pending::new(self.sink(sink), AsyncStreamSink::abort, scratch, outcome);
        async move {
            dispatch_async!(access, |login| {
                let transfer = self
                    .prepare(transport, login, pending.scratch.as_slice())
                    .map_err(DownloadError::Admission)?;
                transport
                    .download_prepared(
                        transfer,
                        &mut pending.sink,
                        pending.scratch.as_mut_slice(),
                        pending.outcome,
                    )
                    .await
                    .map_err(DownloadError::Transfer)
            })
        }
    }

    /// Download into a transactional local-async sink. Cancellation aborts
    /// tentative output even before the first poll. Requires a registry login.
    pub fn execute_local_async<'a, T, D>(
        &'a self,
        transport: &'a T,
        access: Access<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, DownloadError<T::Error, D::Error>>> + 'a
    where
        T: LocalTransferExecutor + ?Sized,
        D: LocalAsyncStreamSink,
    {
        let mut pending = Pending::new(
            self.local_sink(sink),
            LocalAsyncStreamSink::abort_local,
            scratch,
            outcome,
        );
        async move {
            dispatch_async!(access, |login| {
                let transfer = self
                    .prepare(transport, login, pending.scratch.as_slice())
                    .map_err(DownloadError::Admission)?;
                transport
                    .download_prepared_local(
                        transfer,
                        &mut pending.sink,
                        pending.scratch.as_mut_slice(),
                        pending.outcome,
                    )
                    .await
                    .map_err(DownloadError::Transfer)
            })
        }
    }
}
