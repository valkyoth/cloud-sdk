use super::*;
use cloud_sdk::transport::{
    BlockingStreamSink, BlockingStreamSource, StreamExecutionError, StreamRead,
    StreamReplayability, drive_blocking_stream,
};
use tokio::runtime::Runtime;

struct Source<'a, S> {
    inner: &'a mut S,
    deadline: Instant,
}

impl<S: BlockingStreamSource> BlockingStreamSource for Source<'_, S> {
    type Error = RawHttpError;

    fn replayability(&self) -> StreamReplayability<'_> {
        self.inner.replayability()
    }

    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, Self::Error> {
        if Instant::now() >= self.deadline {
            return Err(RawHttpError::TimedOut);
        }
        let read = self.inner.read_chunk(output);
        if Instant::now() >= self.deadline {
            return Err(RawHttpError::TimedOut);
        }
        read.map_err(|_| RawHttpError::RequestFailed)
    }
}

// Keep the caller's source outside Tokio: it may itself be a live blocking
// response with a private runtime. Drive HTTP on backpressure and at commit.
struct Sink<'a, F> {
    runtime: &'a Runtime,
    exchange: Exchange<'a, F>,
    inner: UploadSink,
}

impl<F: Future<Output = Result<ResponseCompletion, RawTransportFailure>>> BlockingStreamSink
    for Sink<'_, F>
{
    type Error = RawTransportFailure;

    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, Self::Error> {
        let exchange = &mut self.exchange;
        self.runtime.block_on(async {
            let mut write = core::pin::pin!(self.inner.write_chunk(input));
            timeout_at(
                exchange.deadline,
                poll_fn(|cx| {
                    exchange.check_deadline()?;
                    if let Poll::Ready(result) = write.as_mut().poll(cx) {
                        return Poll::Ready(result.map_err(|error| exchange.failure(error)));
                    }
                    // A final response while this write is pending is premature.
                    exchange
                        .poll(cx, false)?
                        .map(|_| Err(exchange.failure(RawHttpError::RequestFailed)))
                }),
            )
            .await
            .unwrap_or_else(|_| Err(exchange.failure(RawHttpError::TimedOut)))
        })
    }

    fn commit(&mut self) -> Result<(), Self::Error> {
        let exchange = &mut self.exchange;
        let mut commit = core::pin::pin!(self.inner.commit());
        self.runtime.block_on(poll_fn(|cx| {
            exchange.check_before_resume(cx)?;
            commit
                .as_mut()
                .poll(cx)
                .map_err(|error| exchange.failure(error))
        }))
    }

    fn abort(&mut self, partial: StreamPartialState) {
        self.inner.abort(partial);
    }
}

impl RawHyperClient {
    pub(crate) fn execute_upload_blocking<'buffer, S: BlockingStreamSource>(
        &self,
        runtime: &Runtime,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        mut upload: RawUpload<'_, S>,
        response: &mut impl RawResponseSink<'buffer>,
    ) -> Result<ResponseCompletion, RawTransportFailure> {
        let method = request.method();
        let UploadSetup {
            request,
            sink,
            state,
        } = self.prepare_upload(request, policy, &upload)?;
        let mut source = Source {
            inner: upload.source,
            deadline: sink.deadline,
        };
        let future = core::pin::pin!(self.execute_timed(method, request, policy, response, &state));
        let mut sink = Sink {
            runtime,
            exchange: Exchange::new(future, &state, &sink),
            inner: sink,
        };
        drive_blocking_stream(
            upload.policy,
            &mut source,
            &mut sink,
            upload.scratch.as_mut_slice(),
            &mut StreamOutcome::new(),
        )
        .map_err(|error| match error {
            StreamExecutionError::Sink(failure) => failure,
            StreamExecutionError::Source(error) => sink.exchange.failure(error),
            _ => sink.exchange.failure(RawHttpError::RequestFailed),
        })?;
        let exchange = &mut sink.exchange;
        runtime.block_on(async {
            timeout_at(exchange.deadline, poll_fn(|cx| exchange.poll(cx, true)))
                .await
                .unwrap_or_else(|_| Err(exchange.failure(RawHttpError::TimedOut)))
        })
    }
}
