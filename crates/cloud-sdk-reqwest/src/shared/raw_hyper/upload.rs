use super::*;
use cloud_sdk::transport::{
    AsyncStreamSink, EndpointIdentity, PreparedTransfer, StreamFraming, StreamKind, StreamOutcome,
    StreamPartialState, StreamPolicy, StreamSinkMode, TransferAuthorization,
};
#[cfg(feature = "async-rustls")]
use cloud_sdk::transport::{
    AsyncStreamSource, LocalAsyncStreamSource, drive_async_stream, drive_local_stream,
};
use cloud_sdk_sanitization::SecretBuffer;
use core::{pin::Pin, task::Context};
use hyper::body::{Body, Frame, SizeHint};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

#[cfg(any(feature = "blocking-rustls", feature = "blocking-rustls-webpki-roots"))]
mod blocking;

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
pub(super) const BODY_DRAINED: u8 = 4;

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
        if self.last.is_some() {
            // Give the reactor and Hyper's connection task a chance to surface
            // a waiting response before either driver releases the last frame.
            // This is not a barrier against a concurrent reply on the wire.
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
        }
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

struct UploadSetup {
    request: http::Request<RequestBody>,
    sink: UploadSink,
    state: Arc<ResponseState>,
}

// Both drivers poll the same HTTP exchange. A source may fail before its
// first poll, and a final response may arrive before the producer finishes.
struct Exchange<'a, F> {
    future: Pin<&'a mut F>,
    state: &'a ResponseState,
    deadline: Instant,
    dispatched: bool,
}

impl<'a, F: Future<Output = Result<ResponseCompletion, RawTransportFailure>>> Exchange<'a, F> {
    fn new(future: Pin<&'a mut F>, state: &'a ResponseState, sink: &UploadSink) -> Self {
        Self {
            future,
            state,
            deadline: sink.deadline,
            dispatched: false,
        }
    }

    fn failure(&self, error: RawHttpError) -> RawTransportFailure {
        if self.state.prepared_upload.is_some() && !self.dispatched {
            TransportFailure::not_sent(error)
        } else {
            self.state.after_dispatch(error)
        }
    }

    fn check_deadline(&self) -> Result<(), RawTransportFailure> {
        if Instant::now() >= self.deadline {
            return Err(self.failure(RawHttpError::TimedOut));
        }
        Ok(())
    }

    fn check_before_resume(&mut self, cx: &mut Context<'_>) -> Result<(), RawTransportFailure> {
        // Never start a request just to check for a response.
        if self.dispatched
            && self.state.prepared_upload.is_some()
            && let Poll::Ready(result) = self.poll(cx, false)
        {
            result?;
            return Err(self.failure(RawHttpError::RequestFailed));
        }
        self.check_deadline()
    }

    fn poll(
        &mut self,
        cx: &mut Context<'_>,
        uploaded: bool,
    ) -> Poll<Result<ResponseCompletion, RawTransportFailure>> {
        // A synchronous callback may have consumed the budget.
        self.check_deadline()?;
        self.dispatched = true;
        let result = self.future.as_mut().poll(cx);
        let received = self.state.final_status.load(Ordering::Acquire) != 0;
        if !uploaded && (received || matches!(result, Poll::Ready(Ok(_)))) {
            if self.state.prepared_upload.is_some() {
                return Poll::Ready(Err(self.failure(RawHttpError::RequestFailed)));
            }
            return Poll::Ready(Err(TransportFailure::response_started(
                RawHttpError::RequestFailed,
            )));
        }
        result
    }
}

#[cfg(feature = "async-rustls")]
macro_rules! execute_upload {
    ($name:ident, $source:path, $driver:path $(, $send:ident)?) => {
        pub(crate) async fn $name<'buffer, S: $source $(+ $send)?>(
            &self, request: TransportRequest<'_>, policy: RawResponsePolicy<'_>,
            mut upload: RawUpload<'_, S>, response: &mut impl RawResponseSink<'buffer>,
        ) -> Result<ResponseCompletion, RawTransportFailure> {
            let method = request.method();
            let UploadSetup { request, mut sink, state } =
                self.prepare_upload(request, policy, &upload)?;
            let future = core::pin::pin!(self.execute_timed(
                method, request, policy, response, &state,
            ));
            let mut exchange = Exchange::new(future, &state, &sink);
            let mut outcome = StreamOutcome::new();
            let mut producer = core::pin::pin!($driver(
                upload.policy, upload.source, &mut sink, upload.scratch.as_mut_slice(), &mut outcome,
            ));
            let mut uploaded = false;
            let deadline = exchange.deadline;
            let operation = poll_fn(|cx| {
                if !uploaded {
                    exchange.check_before_resume(cx)?;
                    match producer.as_mut().poll(cx) {
                        Poll::Ready(Ok(_)) => uploaded = true,
                        Poll::Ready(Err(error)) => {
                            let error = match error {
                                cloud_sdk::transport::StreamExecutionError::Sink(error) => error,
                                _ => RawHttpError::RequestFailed,
                            };
                            return Poll::Ready(Err(exchange.failure(error)));
                        }
                        Poll::Pending if exchange.dispatched && state.prepared_upload.is_some() => {
                            return Poll::Pending;
                        }
                        Poll::Pending => {}
                    }
                }
                exchange.poll(cx, uploaded)
            });
            timeout_at(deadline, operation).await
                .unwrap_or_else(|_| Err(exchange.failure(RawHttpError::TimedOut)))
        }
    }
}
impl RawHyperClient {
    #[cfg(feature = "async-rustls")]
    execute_upload!(execute_upload, AsyncStreamSource, drive_async_stream, Send);
    #[cfg(feature = "async-rustls")]
    execute_upload!(
        execute_upload_local,
        LocalAsyncStreamSource,
        drive_local_stream
    );

    fn prepare_upload<S>(
        &self,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        upload: &RawUpload<'_, S>,
    ) -> Result<UploadSetup, RawTransportFailure> {
        let deadline = self.stream_deadline()?;
        let length = self
            .validate_upload(&request, upload)
            .map_err(TransportFailure::not_sent)?;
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
            receiver,
            state: Arc::clone(&upload_state),
            remaining: length,
            deadline,
        });
        request
            .headers_mut()
            .insert(http::header::CONTENT_LENGTH, HeaderValue::from(length));
        let state = Arc::new(ResponseState {
            prepared_upload: prepared_transfer.then(|| Arc::clone(&upload_state)),
            ..ResponseState::new(policy.informational_limit())
        });
        let observer = Arc::clone(&state);
        hyper::ext::on_informational(&mut request, move |head| {
            observer.observe_informational(head.status().as_u16());
        });
        let sink = UploadSink {
            sender: Some(sender),
            state: upload_state,
            remaining: prepared_transfer.then_some(length),
            last: None,
            deadline,
        };
        Ok(UploadSetup {
            request,
            sink,
            state,
        })
    }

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
