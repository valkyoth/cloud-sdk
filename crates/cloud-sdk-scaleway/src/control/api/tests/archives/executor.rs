use super::*;
use cloud_sdk_testkit::StreamFixtureError;
use core::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Reply {
    Complete,
    Status(u16),
    OmittedSource,
    Uncommitted,
    Body,
    WrongMedia,
    UnknownDelivery,
    NotSent,
    Short,
    Long,
    OmittedSink,
}

pub(super) struct Probe<'a> {
    pub endpoint: EndpointIdentity<'a>,
    method: Method,
    target: &'a str,
    pub reply: Reply,
    calls: AtomicUsize,
}

type Fault = TransportFailure<StreamFixtureError>;
const FAULT: StreamFixtureError = StreamFixtureError::InjectedSourceFault;

impl<'a> Probe<'a> {
    pub(super) fn new(destination: Destination<'a>, method: Method, target: &'a str) -> Self {
        Self {
            endpoint: destination.identity(),
            method,
            target,
            reply: Reply::Complete,
            calls: AtomicUsize::new(0),
        }
    }

    pub(super) fn calls(&self) -> usize {
        self.calls.load(Ordering::Acquire)
    }

    fn inspect(&self, transfer: &PreparedTransfer<'_>) {
        self.calls.fetch_add(1, Ordering::AcqRel);
        assert!(matches!(
            transfer.authorization(),
            TransferAuthorization::PresignedQuery
        ));
        assert_eq!(transfer.expected(), self.endpoint);
        let wire = transfer.request();
        assert_eq!(wire.method(), self.method);
        assert!(wire.target().as_str() == self.target);
        assert!(wire.body().is_empty());
        assert_eq!(transfer.policy().framing(), StreamFraming::Declared(7));
        assert_eq!(transfer.policy().limits(), limits());
        let fields = wire.headers().as_slice();
        // Content-Length is synthesized from framing; Host from expected().
        // No control-plane credential or caller-selected field is admissible.
        if self.method == Method::Put {
            let [field] = fields else {
                unreachable!("wrong PUT headers")
            };
            assert_eq!(field.name().as_str(), "content-type");
            assert!(field.value().as_str() == "application/octet-stream");
            assert_eq!(transfer.policy().kind(), StreamKind::FiniteUpload);
            assert_eq!(transfer.policy().sink_mode(), StreamSinkMode::Direct);
        } else {
            assert!(fields.is_empty());
            assert_eq!(transfer.policy().kind(), StreamKind::FiniteDownload);
            assert_eq!(transfer.policy().sink_mode(), StreamSinkMode::Transactional);
        }
        let debug = format!("{transfer:?} {:?}", transfer.authorization());
        assert!(!debug.contains("FIXTURE") && !debug.contains(".zip"));
    }

    fn finish(&self, writer: &mut ResponseWriter<'_>) -> Result<(), Fault> {
        if self.reply == Reply::Uncommitted {
            return Ok(());
        }
        let mut attempt = ok(writer.begin_attempt());
        let status = match self.reply {
            Reply::UnknownDelivery => return Err(TransportFailure::possibly_sent(FAULT)),
            Reply::Status(code) => ok(StatusCode::new(code).ok_or(())),
            _ => StatusCode::OK,
        };
        let mut len = 0;
        if self.reply == Reply::Body {
            ok(attempt.body_mut()).fill(0xff);
            len = 1;
        }
        if self.reply == Reply::WrongMedia {
            ok(ok(attempt.headers_mut()).try_push(
                "content-type",
                b"text/html",
                HeaderSensitivity::Public,
            ));
        }
        ok(attempt.commit(status, len, ResponseMetadata::EMPTY));
        Ok(())
    }

    fn data(&self) -> StreamFixtureSource<'static> {
        ok(StreamFixtureSource::new(match self.reply {
            Reply::Short => &[b"PK"],
            Reply::Long => &[b"PK", b"123", b"456"],
            _ => CHUNKS,
        }))
    }
}

impl BoundTransport for Probe<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.endpoint)
    }
}

macro_rules! upload {
    ($probe:ident, $transfer:ident, $policy:ident, $source:ident, $scratch:ident, $response:ident,
        $driver:ident $(, $wait:ident)?) => {{
        $probe.inspect(&$transfer);
        assert_eq!($policy.body_limit(StatusCode::OK), 0);
        assert_eq!($source.replayability(), StreamReplayability::NotReplayable);
        if $probe.reply == Reply::NotSent {
            return Err(TransportFailure::not_sent(FAULT));
        }
        if $probe.reply != Reply::OmittedSource {
            let mut output = [0; 7];
            let mut sink = ok(StreamFixtureSink::new(&mut output, 2));
            let mut outcome = StreamOutcome::new();
            $driver($transfer.policy(), $source, &mut sink, $scratch, &mut outcome)$(.$wait)?
                .map_err(|_| TransportFailure::possibly_sent(FAULT))?;
            assert!(sink.is_committed());
            assert_eq!(sink.bytes(), BYTES);
        }
        $probe.finish($response)
    }};
}

macro_rules! download {
    ($probe:ident, $transfer:ident, $sink:ident, $scratch:ident, $outcome:ident,
        $driver:ident, $abort:ident $(, $wait:ident)?) => {{
        $probe.inspect(&$transfer);
        if let Reply::Status(code) = $probe.reply {
            $sink.$abort(StreamPartialState::Clean);
            return Err(TransportFailure::response_started_with_status(
                ok(StatusCode::new(code).ok_or(())), StreamExecutionError::Source(FAULT)));
        }
        let mut source = $probe.data();
        if $probe.reply == Reply::OmittedSink {
            let mut output = [0; 7];
            let mut other = ok(StreamFixtureSink::new(&mut output, 2));
            return $driver($transfer.policy(), &mut source, &mut other, $scratch, $outcome)$(.$wait)?
                .map_err(|_| TransportFailure::response_started(StreamExecutionError::Source(FAULT)));
        }
        $driver($transfer.policy(), &mut source, $sink, $scratch, $outcome)$(.$wait)?
            .map_err(TransportFailure::response_started)
    }};
}

impl BlockingTransferExecutor for Probe<'_> {
    type Error = StreamFixtureError;

    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        transfer: PreparedTransfer<'_>,
        policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Fault> {
        upload!(
            self,
            transfer,
            policy,
            source,
            scratch,
            response,
            drive_blocking_stream
        )
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        download!(
            self,
            transfer,
            sink,
            scratch,
            outcome,
            drive_blocking_stream,
            abort
        )
    }
}

impl AsyncTransferExecutor for Probe<'_> {
    type Error = StreamFixtureError;

    async fn upload_prepared<'a, 'b: 'a, S: AsyncStreamSource + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> Result<(), Fault> {
        upload!(
            self,
            transfer,
            policy,
            source,
            scratch,
            response,
            drive_async_stream,
            await
        )
    }

    async fn download_prepared<'a, D: AsyncStreamSink + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        download!(
            self,
            transfer,
            sink,
            scratch,
            outcome,
            drive_async_stream,
            abort,
            await
        )
    }
}

impl LocalTransferExecutor for Probe<'_> {
    type Error = StreamFixtureError;

    async fn upload_prepared_local<'a, 'b: 'a, S: LocalAsyncStreamSource + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> Result<(), Fault> {
        upload!(
            self,
            transfer,
            policy,
            source,
            scratch,
            response,
            drive_local_stream,
            await
        )
    }

    async fn download_prepared_local<'a, D: LocalAsyncStreamSink + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        download!(
            self,
            transfer,
            sink,
            scratch,
            outcome,
            drive_local_stream,
            abort_local,
            await
        )
    }
}
