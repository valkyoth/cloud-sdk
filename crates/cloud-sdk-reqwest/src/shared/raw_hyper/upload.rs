use super::*;
use cloud_sdk::transport::{
    AsyncStreamSink, EndpointIdentity, LocalAsyncStreamSource, PreparedTransfer, StreamFraming,
    StreamKind, StreamOutcome, StreamPartialState, StreamPolicy, StreamSinkMode,
    TransferAuthorization, drive_local_stream,
};
#[cfg(feature = "async-rustls")]
use cloud_sdk::transport::{AsyncStreamSource, drive_async_stream};
use cloud_sdk_sanitization::SecretBuffer;
use core::{pin::Pin, task::Context};
use hyper::body::{Body, Frame, SizeHint};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

/// One-shot, destination-bound upload over caller-owned source and scratch.
/// Construction immediately arms scratch cleanup, including unpolled drops.
/// Authorization is the complete provider-validated value, without an inferred
/// prefix. Caller-owned source and credential storage remain caller obligations.
pub struct RawUpload<'a, S> {
    expected: EndpointIdentity<'a>,
    authorization: UploadAuthorization<'a>,
    source: &'a mut S,
    policy: StreamPolicy,
    scratch: SecretBuffer<'a>,
}
enum UploadAuthorization<'a> {
    Explicit(cloud_sdk::transport::HeaderValue<'a>),
    Prepared(TransferAuthorization<'a>),
}
impl<'a, S> RawUpload<'a, S> {
    /// Arms one finite, declared-length direct upload. Invalid policies are
    /// rejected before dispatch. Reusing the source never authorizes replay.
    pub fn new(
        expected: EndpointIdentity<'a>,
        authorization: cloud_sdk::transport::HeaderValue<'a>,
        source: &'a mut S,
        policy: StreamPolicy,
        scratch: &'a mut [u8],
    ) -> Self {
        cloud_sdk_sanitization::sanitize_bytes(scratch);
        Self {
            expected,
            authorization: UploadAuthorization::Explicit(authorization),
            source,
            policy,
            scratch: SecretBuffer::new(scratch),
        }
    }

    pub(crate) fn prepared(
        transfer: PreparedTransfer<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
    ) -> (TransportRequest<'a>, Self) {
        cloud_sdk_sanitization::sanitize_bytes(scratch);
        (
            transfer.request(),
            Self {
                expected: transfer.expected(),
                authorization: UploadAuthorization::Prepared(transfer.authorization()),
                source,
                policy: transfer.policy(),
                scratch: SecretBuffer::new(scratch),
            },
        )
    }
}
impl<S> core::fmt::Debug for RawUpload<'_, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RawUpload([redacted])")
    }
}

const PRODUCER_DONE: u8 = 1;
const ABORTED: u8 = 2;
const BODY_DRAINED: u8 = 4;

pub(super) struct UploadBody {
    receiver: mpsc::Receiver<Bytes>,
    state: Arc<AtomicU8>,
    remaining: u64,
    deadline: Instant,
}
impl Body for UploadBody {
    type Data = Bytes;
    type Error = RawHttpError;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, RawHttpError>>> {
        if Instant::now() >= self.deadline {
            return Poll::Ready(Some(Err(RawHttpError::TimedOut)));
        }
        if self.state.load(Ordering::Acquire) & ABORTED != 0 {
            return Poll::Ready(Some(Err(RawHttpError::RequestFailed)));
        }
        match self.receiver.poll_recv(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(bytes)) => {
                let Some(remaining) = u64::try_from(bytes.len())
                    .ok()
                    .and_then(|len| self.remaining.checked_sub(len))
                else {
                    return Poll::Ready(Some(Err(RawHttpError::RequestFailed)));
                };
                self.remaining = remaining;
                if remaining == 0 {
                    self.state.fetch_or(BODY_DRAINED, Ordering::Release);
                }
                Poll::Ready(Some(Ok(Frame::data(bytes))))
            }
            Poll::Ready(None)
                if self.remaining == 0
                    && self.state.load(Ordering::Acquire) & PRODUCER_DONE != 0 =>
            {
                Poll::Ready(None)
            }
            Poll::Ready(None) => Poll::Ready(Some(Err(RawHttpError::RequestFailed))),
        }
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.remaining)
    }
}

struct UploadSink {
    sender: Option<mpsc::Sender<Bytes>>,
    state: Arc<AtomicU8>,
    remaining: Option<u64>,
    last: Option<Bytes>,
    deadline: Instant,
}
impl AsyncStreamSink for UploadSink {
    type Error = RawHttpError;
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        let permit = self
            .sender
            .as_ref()
            .ok_or(RawHttpError::RequestFailed)?
            .reserve()
            .await
            .map_err(|_| RawHttpError::RequestFailed)?;
        if Instant::now() >= self.deadline {
            return Err(RawHttpError::TimedOut);
        }
        let bytes = SanitizedBody::copy_from(input)
            .map_err(|_| RawHttpError::RequestBodyAllocationFailed)?
            .into_bytes();
        if let Some(remaining) = &mut self.remaining {
            *remaining = u64::try_from(bytes.len())
                .ok()
                .and_then(|n| remaining.checked_sub(n))
                .ok_or(RawHttpError::RequestFailed)?;
            // A peer may consider Content-Length bytes a complete operation.
            // Keep the final chunk until the source has proved EOF. We hold
            // the sole sender and have already reserved capacity for it.
            if *remaining == 0 {
                self.last = Some(bytes);
                return Ok(input.len());
            }
        }
        permit.send(bytes);
        Ok(input.len())
    }
    async fn commit(&mut self) -> Result<(), Self::Error> {
        if Instant::now() >= self.deadline {
            return Err(RawHttpError::TimedOut);
        }
        if let Some(remaining) = self.remaining {
            if remaining != 0 {
                return Err(RawHttpError::RequestFailed);
            }
            self.sender
                .as_ref()
                .ok_or(RawHttpError::RequestFailed)?
                .try_send(self.last.take().ok_or(RawHttpError::RequestFailed)?)
                .map_err(|_| RawHttpError::RequestFailed)?;
        }
        self.state.fetch_or(PRODUCER_DONE, Ordering::Release);
        self.sender.take();
        Ok(())
    }
    fn abort(&mut self, _: StreamPartialState) {
        self.state.store(ABORTED, Ordering::Release);
        self.sender.take();
    }
}
impl Drop for UploadSink {
    fn drop(&mut self) {
        if self.sender.is_some()
            || (self.remaining.is_some() && self.state.load(Ordering::Acquire) & BODY_DRAINED == 0)
        {
            self.state.store(ABORTED, Ordering::Release);
        }
    }
}

macro_rules! execute_upload {
    ($name:ident, $source:path, $driver:path $(, $send:ident)?) => {
        pub(crate) async fn $name<'buffer, S: $source $(+ $send)?>(
            &self, request: TransportRequest<'_>, policy: RawResponsePolicy<'_>,
            mut upload: RawUpload<'_, S>, response: &mut impl RawResponseSink<'buffer>,
        ) -> Result<ResponseCompletion, RawTransportFailure> {
            let deadline = Instant::now().checked_add(self.timeouts.total())
                .ok_or_else(|| TransportFailure::not_sent(RawHttpError::TimedOut))?;
            let length = self.validate_upload(&request, &upload).map_err(TransportFailure::not_sent)?;
            let method = request.method();
            let prepared_transfer = matches!(upload.authorization, UploadAuthorization::Prepared(_));
            let mut request = match upload.authorization {
                UploadAuthorization::Explicit(value) => {
                    let authorization = super::super::sensitive_header_value(value.as_str().as_bytes())
                        .map_err(|_| TransportFailure::not_sent(RawHttpError::HeaderRejected))?;
                    self.prepare_request(request, Some(authorization))?
                }
                UploadAuthorization::Prepared(value) => self.prepare_transfer(request, value)?,
            };
            let (sender, receiver) = mpsc::channel(1);
            let upload_state = Arc::new(AtomicU8::new(0));
            *request.body_mut() = RequestBody::Upload(UploadBody {
                receiver, state: Arc::clone(&upload_state), remaining: length, deadline,
            });
            request.headers_mut().insert(http::header::CONTENT_LENGTH, HeaderValue::from(length));
            let state = Arc::new(ResponseState {
                prepared_transfer,
                ..ResponseState::new(policy.informational_limit())
            });
            let observer = Arc::clone(&state);
            hyper::ext::on_informational(&mut request, move |head| observer.observe_informational(head.status().as_u16()));
            let operation = async {
                let mut sink = UploadSink {
                    sender: Some(sender),
                    state: Arc::clone(&upload_state),
                    remaining: prepared_transfer.then_some(length),
                    last: None,
                    deadline,
                };
                let mut outcome = StreamOutcome::new();
                let mut producer = core::pin::pin!($driver(upload.policy, upload.source, &mut sink, upload.scratch.as_mut_slice(), &mut outcome));
                let mut exchange = core::pin::pin!(self.execute_timed(method, request, policy, response, &state));
                let mut uploaded = false;
                let mut dispatched = false;
                poll_fn(|cx| {
                    let failed = |error| if prepared_transfer && !dispatched {
                        TransportFailure::not_sent(error)
                    } else {
                        upload_failure(&state, error)
                    };
                    if Instant::now() >= deadline {
                        return Poll::Ready(Err(failed(RawHttpError::TimedOut)));
                    }
                    if !uploaded {
                        match producer.as_mut().poll(cx) {
                            Poll::Ready(Ok(_)) => uploaded = true,
                            Poll::Ready(Err(error)) => {
                                let error = match error {
                                    cloud_sdk::transport::StreamExecutionError::Sink(error) => error,
                                    _ => RawHttpError::RequestFailed,
                                };
                                return Poll::Ready(Err(failed(error)));
                            }
                            Poll::Pending => {}
                        }
                    }
                    // A synchronous callback may have consumed the budget.
                    if Instant::now() >= deadline {
                        return Poll::Ready(Err(failed(RawHttpError::TimedOut)));
                    }
                    dispatched = true;
                    let result = exchange.as_mut().poll(cx);
                    // A completed producer may still have the final chunk queued.
                    if state.final_status.load(Ordering::Acquire) != 0
                        && (!uploaded || prepared_transfer && upload_state.load(Ordering::Acquire) & BODY_DRAINED == 0)
                    {
                        return Poll::Ready(Err(upload_failure(&state, RawHttpError::RequestFailed)));
                    }
                    match result {
                        Poll::Ready(Ok(_)) if !uploaded => Poll::Ready(Err(TransportFailure::response_started(RawHttpError::RequestFailed))),
                        other => other,
                    }
                }).await
            };
            timeout_at(deadline, operation).await
                .unwrap_or_else(|_| Err(upload_failure(&state, RawHttpError::TimedOut)))
        }
    }
}
impl RawHyperClient {
    #[cfg(feature = "async-rustls")]
    execute_upload!(execute_upload, AsyncStreamSource, drive_async_stream, Send);
    execute_upload!(
        execute_upload_local,
        LocalAsyncStreamSource,
        drive_local_stream
    );

    fn validate_upload<S>(
        &self,
        request: &TransportRequest<'_>,
        upload: &RawUpload<'_, S>,
    ) -> Result<u64, RawHttpError> {
        match upload.authorization {
            UploadAuthorization::Explicit(_) => self.check_authorized_target(upload.expected)?,
            UploadAuthorization::Prepared(_) => self.check_prepared_target(upload.expected)?,
        }
        if !request.body().is_empty()
            || matches!(request.method(), Method::Get | Method::Head)
            || upload.scratch.as_slice().is_empty()
            || upload.policy.kind() != StreamKind::FiniteUpload
            || upload.policy.sink_mode() != StreamSinkMode::Direct
        {
            return Err(RawHttpError::RequestFailed);
        }
        if request.headers().get("content-type").is_none() {
            return Err(RawHttpError::MissingContentType);
        }
        match upload.policy.framing() {
            StreamFraming::Declared(length) if length > 0 => Ok(length),
            _ => Err(RawHttpError::RequestFailed),
        }
    }
}

#[cfg(any(feature = "blocking-rustls", feature = "blocking-rustls-webpki-roots"))]
impl RawHyperClient {
    pub(crate) async fn execute_upload_blocking<
        'buffer,
        S: cloud_sdk::transport::BlockingStreamSource,
    >(
        &self,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        upload: RawUpload<'_, S>,
        response: &mut impl RawResponseSink<'buffer>,
    ) -> Result<ResponseCompletion, RawTransportFailure> {
        struct Source<'a, S>(&'a mut S);
        impl<S: cloud_sdk::transport::BlockingStreamSource> LocalAsyncStreamSource for Source<'_, S> {
            type Error = S::Error;
            fn replayability(&self) -> cloud_sdk::transport::StreamReplayability<'_> {
                self.0.replayability()
            }
            async fn read_chunk_local<'a>(
                &'a mut self,
                output: &'a mut [u8],
            ) -> Result<cloud_sdk::transport::StreamRead, Self::Error> {
                self.0.read_chunk(output)
            }
        }
        let RawUpload {
            expected,
            authorization,
            source,
            policy: stream_policy,
            scratch,
        } = upload;
        let mut source = Source(source);
        self.execute_upload_local(
            request,
            policy,
            RawUpload {
                expected,
                authorization,
                source: &mut source,
                policy: stream_policy,
                scratch,
            },
            response,
        )
        .await
    }
}
fn upload_failure(state: &ResponseState, error: RawHttpError) -> RawTransportFailure {
    if state.prepared_transfer
        && let Some(status) = StatusCode::new(state.final_status.load(Ordering::Acquire))
    {
        return TransportFailure::response_started_with_status(status, error);
    }
    if state.response_started() {
        TransportFailure::response_started(error)
    } else {
        TransportFailure::possibly_sent(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::transfer_tests::ok;
    use std::time::Duration;

    #[test]
    fn prepared_final_chunk_needs_eof_and_unexpired_budget() {
        let runtime = ok(tokio::runtime::Builder::new_current_thread().build());
        runtime.block_on(async {
            for mode in ["success", "abort", "expired"] {
                let (sender, mut receiver) = mpsc::channel(1);
                let deadline = Instant::now()
                    .checked_add(Duration::from_secs(2))
                    .unwrap_or_else(|| unreachable!());
                let mut sink = UploadSink {
                    sender: Some(sender),
                    state: Arc::new(AtomicU8::new(0)),
                    remaining: Some(4),
                    last: None,
                    deadline,
                };
                assert_eq!(sink.write_chunk(b"ab").await, Ok(2));
                assert_eq!(ok(receiver.try_recv()).as_ref(), b"ab");
                assert_eq!(sink.write_chunk(b"cd").await, Ok(2));
                assert_eq!(receiver.try_recv(), Err(mpsc::error::TryRecvError::Empty));
                match mode {
                    "success" => {
                        ok(sink.commit().await);
                        assert_eq!(ok(receiver.try_recv()).as_ref(), b"cd");
                    }
                    "abort" => sink.abort(StreamPartialState::Dirty),
                    _ => {
                        sink.deadline = Instant::now();
                        assert_eq!(sink.commit().await, Err(RawHttpError::TimedOut));
                    }
                }
                drop(sink);
                assert!(receiver.try_recv().is_err());
            }
        });
    }
}
