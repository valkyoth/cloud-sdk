use super::*;
use core::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Reply {
    Status(u16),
    AfterHead(u16),
    NotSent,
    Unknown,
    Uncommitted,
    Pending,
}

pub(super) struct Probe<'a> {
    pub(super) endpoint: EndpointIdentity<'a>,
    pub(super) changed: Option<EndpointIdentity<'a>>,
    target: RequestTarget<'a>,
    method: Method,
    credential: &'a str,
    pub(super) reply: Reply,
    pub(super) expected: &'a [u8],
    #[cfg(feature = "sigv4")]
    pub(super) signed: &'a [crate::signing::WireHeader<'a>],
    queries: AtomicUsize,
    calls: AtomicUsize,
}

impl<'a> Probe<'a> {
    pub(super) fn new(plan: &Plan<'a>, credential: &'a str) -> Self {
        Self {
            endpoint: plan.bound.destination().identity(),
            changed: None,
            target: plan.wire.target(),
            method: plan.wire.method(),
            credential,
            reply: Reply::Status(200),
            expected: b"data",
            queries: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            #[cfg(feature = "sigv4")]
            signed: &[],
        }
    }

    pub(super) fn calls(&self) -> usize {
        self.calls.load(Ordering::Acquire)
    }

    fn inspect(&self, transfer: &PreparedTransfer<'_>) {
        self.calls.fetch_add(1, Ordering::AcqRel);
        assert_eq!(transfer.expected(), self.endpoint);
        let request = transfer.request();
        assert_eq!(request.target(), self.target);
        assert_eq!(request.method(), self.method);
        assert!(request.body().is_empty());
        match transfer.authorization() {
            TransferAuthorization::PresignedQuery => unreachable!("expected a credential field"),
            TransferAuthorization::Authorization(value) => {
                assert!(self.credential.contains(' '));
                assert!(value.as_str() == self.credential);
            }
            TransferAuthorization::Named { name, value } => {
                assert_eq!(name, "X-Token");
                assert!(value.as_str() == self.credential);
            }
        }
        if self.credential.starts_with("AWS4-") {
            #[cfg(feature = "sigv4")]
            for expected in self.signed {
                match expected.name() {
                    "host" => assert_eq!(expected.value(), self.endpoint.host()),
                    "content-length" => assert_eq!(
                        transfer.policy().framing(),
                        StreamFraming::Declared(ok(expected.value().parse()))
                    ),
                    "authorization" => assert!(self.credential == expected.value()),
                    name => assert!(
                        request
                            .headers()
                            .get(name)
                            .is_some_and(|field| field.value().as_str() == expected.value())
                    ),
                }
            }
            for field in request.headers().as_slice() {
                assert_eq!(field.sensitivity(), HeaderSensitivity::Sensitive);
            }
            assert!(request.headers().get("x-amz-date").is_some());
            assert!(request.headers().get("host").is_none());
            assert!(request.headers().get("content-length").is_none());
        }
    }

    fn result(&self) -> Result<StatusCode, TransportFailure<&'static str>> {
        let status = |code| StatusCode::new(code).unwrap_or_else(|| unreachable!());
        match self.reply {
            Reply::Status(code) => Ok(status(code)),
            Reply::NotSent => Err(TransportFailure::not_sent("fixture transport")),
            Reply::AfterHead(code) => Err(TransportFailure::response_started_with_status(
                status(code),
                "fixture reply",
            )),
            Reply::Unknown => Err(TransportFailure::possibly_sent("fixture unknown")),
            Reply::Uncommitted | Reply::Pending => Ok(StatusCode::OK),
        }
    }

    fn finish_upload(
        &self,
        response: &mut ResponseWriter<'_>,
        sink: &StreamFixtureSink<'_>,
    ) -> Result<(), TransportFailure<&'static str>> {
        assert!(sink.is_committed());
        assert!(sink.bytes() == self.expected);
        let status = self.result()?;
        if self.reply != Reply::Uncommitted {
            ok(ok(response.begin_attempt()).commit(status, 0, ResponseMetadata::EMPTY));
        }
        Ok(())
    }
}

impl BoundTransport for Probe<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        if self.queries.fetch_add(1, Ordering::AcqRel) == 0 {
            Ok(self.endpoint)
        } else {
            Ok(self.changed.unwrap_or(self.endpoint))
        }
    }
}

impl BlockingTransferExecutor for Probe<'_> {
    type Error = &'static str;
    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        transfer: PreparedTransfer<'_>,
        policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), TransportFailure<Self::Error>> {
        self.inspect(&transfer);
        assert_eq!(policy.body_limit(StatusCode::OK), 1024);
        let mut bytes = [0; 1024];
        let mut sink = ok(StreamFixtureSink::new(&mut bytes, 2));
        drive_blocking_stream(
            transfer.policy(),
            source,
            &mut sink,
            scratch,
            &mut StreamOutcome::new(),
        )
        .map_err(|_| TransportFailure::possibly_sent("fixture stream"))?;
        self.finish_upload(response, &sink)
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, cloud_sdk::transport::DownloadFailure<Self::Error, D::Error>>
    {
        self.inspect(&transfer);
        if let Err(error) = self.result() {
            sink.abort(StreamPartialState::Clean);
            return Err(error.map(StreamExecutionError::Source));
        }
        let mut source = ok(StreamFixtureSource::new(&[b"da", b"ta"]));
        drive_blocking_stream(transfer.policy(), &mut source, sink, scratch, outcome)
            .map_err(stream_error)
    }
}

fn stream_error<E>(
    error: StreamExecutionError<cloud_sdk_testkit::StreamFixtureError, E>,
) -> cloud_sdk::transport::DownloadFailure<&'static str, E> {
    let cause = match error {
        StreamExecutionError::Sink(e) => StreamExecutionError::Sink(e),
        StreamExecutionError::Progress(e) => StreamExecutionError::Progress(e),
        _ => StreamExecutionError::Source("fixture source"),
    };
    TransportFailure::response_started_with_status(StatusCode::OK, cause)
}

macro_rules! asynchronous {
    ($executor:ident, $source:ident, $sink:ident, $upload:ident, $download:ident, $drive:ident, $abort:ident $(, $send:ident)?) => {
        impl $executor for Probe<'_> {
            type Error = &'static str;
            async fn $upload<'a, 'b: 'a, S: $source $(+ $send)? + 'a>(
                &'a self, transfer: PreparedTransfer<'a>, policy: RawResponsePolicy<'a>, source: &'a mut S,
                scratch: &'a mut [u8], response: &'a mut ResponseWriter<'b>,
            ) -> Result<(), TransportFailure<Self::Error>> {
                self.inspect(&transfer);
                assert_eq!(policy.body_limit(StatusCode::OK), 1024);
                if self.reply == Reply::Pending {
                    core::future::pending::<()>().await;
                }
                let mut bytes = [0; 1024];
                let mut sink = ok(StreamFixtureSink::new(&mut bytes, 2));
                $drive(transfer.policy(), source, &mut sink, scratch, &mut StreamOutcome::new()).await
                    .map_err(|_| TransportFailure::possibly_sent("fixture stream"))?;
                self.finish_upload(response, &sink)
            }

            async fn $download<'a, D: $sink $(+ $send)? + 'a>(
                &'a self, transfer: PreparedTransfer<'a>, sink: &'a mut D, scratch: &'a mut [u8], outcome: &'a mut StreamOutcome,
            ) -> Result<StreamCompletion, cloud_sdk::transport::DownloadFailure<Self::Error, D::Error>> {
                self.inspect(&transfer);
                if let Err(error) = self.result() {
                    sink.$abort(StreamPartialState::Clean);
                    return Err(error.map(StreamExecutionError::Source));
                }
                let mut source = ok(StreamFixtureSource::new(&[b"da", b"ta"]));
                $drive(transfer.policy(), &mut source, sink, scratch, outcome).await.map_err(stream_error)
            }
        }
    };
}
asynchronous!(
    AsyncTransferExecutor,
    AsyncStreamSource,
    AsyncStreamSink,
    upload_prepared,
    download_prepared,
    drive_async_stream,
    abort,
    Send
);
asynchronous!(
    LocalTransferExecutor,
    LocalAsyncStreamSource,
    LocalAsyncStreamSink,
    upload_prepared_local,
    download_prepared_local,
    drive_local_stream,
    abort_local
);
