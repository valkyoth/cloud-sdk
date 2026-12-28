use super::{sink::Sink, *};
use cloud_sdk::transport::{
    AsyncStreamSink, AsyncTransferExecutor, BlockingStreamSink, BlockingTransferExecutor,
    LocalAsyncStreamSink, LocalTransferExecutor, StreamCompletion, StreamExecutionError,
    StreamOutcome, StreamState,
};
use core::future::Future;

fn failure<E>(cause: StreamExecutionError<E, ArchiveError>) -> ArchiveError {
    match cause {
        StreamExecutionError::Sink(error) => error,
        StreamExecutionError::Source(_) => ArchiveError::Transport,
        StreamExecutionError::EmptyScratch => ArchiveError::Limit,
        _ => ArchiveError::Response,
    }
}

macro_rules! download {
    ($call:ident, $executor:ident, $clock:ident, $sink:ident, $scratch:ident, $outcome:ident,
        $send:ident $(, $wait:ident)?) => {{
        let mut target = [0; MAX_TARGET];
        let mut target = SecretBuffer::new(&mut target);
        let transfer = $call.review.transfer($executor, $clock, &$scratch, &mut target, &[])?;
        let result = $executor.$send(transfer, &mut $sink, $scratch.as_mut_slice(), $outcome)$(.$wait)?
            .map_err(|error| error.map(failure))?;
        if !$sink.committed
            || !result.requires_sink_commit()
            || result.progress().bytes() != $call.review.bytes
            || $outcome.state() != StreamState::Complete
            || $outcome.progress() != result.progress()
        {
            return Err(TransportFailure::response_started(ArchiveError::Response));
        }
        Ok(result)
    }};
}

impl ArchiveDownload<'_> {
    /// Return the charge decision attached to this one download.
    #[must_use]
    pub const fn cost(&self) -> ArchiveCost {
        self.cost
    }

    /// Download a full HTTP 200 response. The sink must hide tentative bytes
    /// until commit and roll them back synchronously on abort.
    pub fn execute_blocking<D: BlockingStreamSink>(
        self,
        executor: &impl BlockingTransferExecutor,
        clock: &(impl PermitClock + ?Sized),
        destination: &mut D,
        bytes: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, ArchiveFailure> {
        *outcome = StreamOutcome::new();
        let mut sink = Sink::<_, false>::new(destination, self.review.bytes, self.sha256, D::abort);
        let mut storage = scratch(bytes);
        download!(
            self,
            executor,
            clock,
            sink,
            storage,
            outcome,
            download_prepared
        )
    }

    /// Arm scratch cleanup and sink abort before returning the future.
    /// No implicit replay, including after cancellation before the first poll.
    pub fn execute_async<'op, D: AsyncStreamSink + Send>(
        self,
        executor: &'op impl AsyncTransferExecutor,
        clock: &'op (impl PermitClock + Sync + ?Sized),
        destination: &'op mut D,
        bytes: &'op mut [u8],
        outcome: &'op mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, ArchiveFailure>> + Send + 'op
    where
        Self: 'op,
    {
        *outcome = StreamOutcome::new();
        let mut sink = Sink::<_, false>::new(destination, self.review.bytes, self.sha256, D::abort);
        let mut storage = scratch(bytes);
        async move {
            download!(
                self,
                executor,
                clock,
                sink,
                storage,
                outcome,
                download_prepared,
                await
            )
        }
    }

    /// A single local asynchronous download, also for non-Send sinks.
    pub fn execute_local_async<'op, D: LocalAsyncStreamSink>(
        self,
        executor: &'op impl LocalTransferExecutor,
        clock: &'op (impl PermitClock + ?Sized),
        destination: &'op mut D,
        bytes: &'op mut [u8],
        outcome: &'op mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, ArchiveFailure>> + 'op
    where
        Self: 'op,
    {
        *outcome = StreamOutcome::new();
        let mut sink =
            Sink::<_, true>::new(destination, self.review.bytes, self.sha256, D::abort_local);
        let mut storage = scratch(bytes);
        async move {
            download!(
                self,
                executor,
                clock,
                sink,
                storage,
                outcome,
                download_prepared_local,
                await
            )
        }
    }
}
