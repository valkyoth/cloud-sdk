//! Sink ownership from API entry through verified response EOF and commit.

use super::{RawHttpError, RawTransportFailure};
use cloud_sdk::transport::{
    DownloadFailure, StatusCode, StreamExecutionError, StreamOutcome, StreamPartialState,
    TransportFailure,
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use tokio::time::Instant;

pub(crate) type Failure<E> = DownloadFailure<RawHttpError, E>;

pub(crate) fn scratch<'a>(bytes: &'a mut [u8], outcome: &mut StreamOutcome) -> SecretBuffer<'a> {
    *outcome = StreamOutcome::new();
    sanitize_bytes(bytes);
    SecretBuffer::new(bytes)
}

pub(crate) fn check_scratch<E>(scratch: &SecretBuffer<'_>) -> Result<(), Failure<E>> {
    if scratch.as_slice().is_empty() {
        return Err(TransportFailure::not_sent(
            StreamExecutionError::EmptyScratch,
        ));
    }
    Ok(())
}

pub(crate) fn open_error<E>(error: RawTransportFailure) -> Failure<E> {
    error.map(StreamExecutionError::Source)
}

pub(crate) enum SinkFailure<E> {
    Expired,
    Sink(E),
}

pub(crate) fn stream_error<E>(
    error: StreamExecutionError<RawTransportFailure, SinkFailure<E>>,
) -> Failure<E> {
    let cause = match error {
        StreamExecutionError::EmptyScratch => StreamExecutionError::EmptyScratch,
        StreamExecutionError::InvalidSourceLength => StreamExecutionError::InvalidSourceLength,
        StreamExecutionError::Progress(error) => StreamExecutionError::Progress(error),
        StreamExecutionError::Source(error) => StreamExecutionError::Source(error.into_error()),
        StreamExecutionError::Sink(SinkFailure::Expired) => {
            StreamExecutionError::Source(RawHttpError::TimedOut)
        }
        StreamExecutionError::Sink(SinkFailure::Sink(error)) => StreamExecutionError::Sink(error),
    };
    TransportFailure::response_started_with_status(StatusCode::OK, cause)
}

// Before the stream driver takes over, dropping the future must still abort
// the caller's sink. Once active, the driver supplies the exact partial state.
pub(crate) struct Transaction<'a, D, const LOCAL: bool> {
    sink: &'a mut D,
    abort: Option<fn(&mut D, StreamPartialState)>,
    pub(crate) deadline: Option<Instant>,
}

impl<'a, D, const LOCAL: bool> Transaction<'a, D, LOCAL> {
    pub(crate) fn new(sink: &'a mut D, abort: fn(&mut D, StreamPartialState)) -> Self {
        Self {
            sink,
            abort: Some(abort),
            deadline: None,
        }
    }

    fn active_deadline<E>(&self) -> Result<Instant, SinkFailure<E>> {
        self.deadline
            .filter(|end| Instant::now() < *end)
            .ok_or(SinkFailure::Expired)
    }

    fn rollback(&mut self, partial: StreamPartialState) {
        if let Some(abort) = self.abort.take() {
            abort(self.sink, partial);
        }
    }
}

impl<D, const LOCAL: bool> Drop for Transaction<'_, D, LOCAL> {
    fn drop(&mut self) {
        self.rollback(StreamPartialState::Clean);
    }
}

#[cfg(any(feature = "blocking-rustls", feature = "blocking-rustls-webpki-roots"))]
impl<D: cloud_sdk::transport::BlockingStreamSink> cloud_sdk::transport::BlockingStreamSink
    for Transaction<'_, D, false>
{
    type Error = SinkFailure<D::Error>;

    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, Self::Error> {
        self.active_deadline()?;
        self.sink.write_chunk(input).map_err(SinkFailure::Sink)
    }

    fn commit(&mut self) -> Result<(), Self::Error> {
        self.active_deadline()?;
        self.sink.commit().map_err(SinkFailure::Sink)?;
        self.abort = None;
        Ok(())
    }

    fn abort(&mut self, partial: StreamPartialState) {
        self.rollback(partial);
    }
}

#[cfg(feature = "async-rustls")]
mod asynchronous {
    use super::*;
    use cloud_sdk::transport::{AsyncStreamSink, LocalAsyncStreamSink};
    use core::future::{Future, poll_fn};
    use core::task::Poll;

    async fn bounded<T, E>(
        deadline: Instant,
        callback: impl Future<Output = Result<T, E>>,
    ) -> Result<T, SinkFailure<E>> {
        let mut callback = core::pin::pin!(callback);
        // A timeout may poll its inner future before checking the timer.
        // Never resume a suspended commit once the deadline has elapsed.
        tokio::time::timeout_at(
            deadline,
            poll_fn(|cx| {
                if Instant::now() >= deadline {
                    return Poll::Ready(Err(SinkFailure::Expired));
                }
                callback.as_mut().poll(cx).map_err(SinkFailure::Sink)
            }),
        )
        .await
        .unwrap_or(Err(SinkFailure::Expired))
    }

    macro_rules! transactional_sink {
        ($local:literal, $contract:ident, $write:ident, $commit:ident, $abort:ident $(, $send:ident)?) => {
            impl<D: $contract $(+ $send)?> $contract for Transaction<'_, D, $local> {
                type Error = SinkFailure<D::Error>;

                async fn $write<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
                    let deadline = self.active_deadline()?;
                    bounded(deadline, self.sink.$write(input)).await
                }

                async fn $commit(&mut self) -> Result<(), Self::Error> {
                    let deadline = self.active_deadline()?;
                    bounded(deadline, self.sink.$commit()).await?;
                    self.abort = None;
                    Ok(())
                }

                fn $abort(&mut self, partial: StreamPartialState) {
                    self.rollback(partial);
                }
            }
        };
    }
    transactional_sink!(false, AsyncStreamSink, write_chunk, commit, abort, Send);
    transactional_sink!(
        true,
        LocalAsyncStreamSink,
        write_chunk_local,
        commit_local,
        abort_local
    );
}
