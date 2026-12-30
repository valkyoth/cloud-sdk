use super::*;
use crate::{
    credentials::{AccessKeyPair, CredentialSnapshot, Credentials},
    signing::StreamingVariant,
    storage::object::Upload,
};
use cloud_sdk::authentication::CredentialTimestamp;
use cloud_sdk_testkit::StreamFixtureSource;

const OBSERVED: CredentialTimestamp = CredentialTimestamp::from_seconds(15);

pub(super) struct Clock(pub u64);

pub(super) const CLOCK: Clock = Clock(1_700_000_000);

impl cloud_sdk::operation::PermitClock for Clock {
    fn now(&self) -> PermitTimestamp {
        PermitTimestamp::from_seconds(self.0)
    }
}
impl StorageClock for Clock {
    fn credential_time(&self) -> CredentialTimestamp {
        OBSERVED
    }
}

pub(super) fn snapshot(c: Storage<'_>) -> CredentialSnapshot<'_, AccessKeyPair> {
    let mut access = *b"TESTACCESS";
    let mut secret = *b"fixture-only";
    let pair = ok(AccessKeyPair::from_mut_bytes(&mut access, &mut secret));
    assert!(access.iter().chain(&secret).all(|b| *b == 0));
    let scope = ok(c.credential_scope());
    let owner = ok(Credentials::new(scope, pair, None, OBSERVED));
    ok(owner.snapshot(scope, OBSERVED))
}

pub(super) fn access<'a>(c: &'a CredentialSnapshot<'a, AccessKeyPair>) -> SigningSnapshot<'a> {
    SigningSnapshot {
        credentials: c,
        clock: &CLOCK,
    }
}

fn inspect(mock: &Mock<'_>, call: &PreparedTransfer<'_>) {
    let TransferAuthorization::Authorization(value) = call.authorization() else {
        unreachable!()
    };
    let request = call.request();
    mock.check(call.expected(), value, request);
    assert!(request.body().is_empty());
    assert!(request.headers().get("content-length").is_none());
    if call.policy().kind() == StreamKind::FiniteUpload {
        assert!(request.headers().get("content-type").is_some());
        if let Some(enc) = request.headers().get("content-encoding") {
            assert_eq!(enc.value().as_str(), "aws-chunked");
            if request.headers().get("x-amz-trailer").is_some() {
                assert!(request.headers().get("x-amz-checksum-sha256").is_none());
            }
        }
    }
}

macro_rules! consume {
    ($mock:ident,$call:ident,$raw:ident,$src:ident,$scratch:ident,$response:ident,$read:expr) => {{
        inspect($mock, &$call);
        if !$mock.early {
            let mut n = 0u64;
            loop {
                match $read.map_err(|_| TransportFailure::possibly_sent(()))? {
                    StreamRead::Chunk(bytes) => {
                        n = n.saturating_add(ok(u64::try_from(bytes)));
                    }
                    StreamRead::End => break,
                    StreamRead::Wait => unreachable!(),
                }
            }
            assert_eq!(StreamFraming::Declared(n), $call.policy().framing());
        }
        BlockingRawHttpExecutor::execute($mock, $call.request(), $raw, $response)
    }};
}

impl BlockingTransferExecutor for Mock<'_> {
    type Error = ();
    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        call: PreparedTransfer<'_>,
        raw: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        writer: &mut ResponseWriter<'_>,
    ) -> core::result::Result<(), TransportFailure<()>> {
        consume!(
            self,
            call,
            raw,
            source,
            scratch,
            writer,
            source.read_chunk(scratch)
        )
    }
    fn download_prepared<D: BlockingStreamSink>(
        &self,
        call: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> core::result::Result<StreamCompletion, DownloadFailure<(), D::Error>> {
        inspect(self, &call);
        self.calls.fetch_add(1, Ordering::SeqCst);
        let chunks = [self.body];
        let mut source = ok(StreamFixtureSource::new(&chunks));
        drive_blocking_stream(call.policy(), &mut source, sink, scratch, outcome)
            .map_err(stream_error)
    }
}

fn stream_error<E>(
    cause: StreamExecutionError<cloud_sdk_testkit::StreamFixtureError, E>,
) -> DownloadFailure<(), E> {
    TransportFailure::response_started_with_status(
        StatusCode::OK,
        match cause {
            StreamExecutionError::Sink(e) => StreamExecutionError::Sink(e),
            StreamExecutionError::Progress(p) => StreamExecutionError::Progress(p),
            _ => StreamExecutionError::Source(()),
        },
    )
}

macro_rules! asynchronous {
    ($executor:ident,$upload:ident,$source:ident,$read:ident,$download:ident,$sink:ident,$drive:ident $(,$send:ident)?)=>{
        impl $executor for Mock<'_>{
            type Error=();
            async fn $upload<'a,'b:'a,S:$source $(+$send)? +'a>(
                &'a self,call:PreparedTransfer<'a>,raw:RawResponsePolicy<'a>,source:&'a mut S,
                scratch:&'a mut [u8],writer:&'a mut ResponseWriter<'b>,
            )->core::result::Result<(),TransportFailure<()>>{
                if self.pending{
                    inspect(self, &call);
                    let StreamRead::Chunk(n) = ok(source.$read(scratch).await.map_err(|_| ())) else {
                        unreachable!()
                    };
                    assert!(n > 0);
                    assert!(matches!(call.policy().framing(), StreamFraming::Declared(length) if ok(u64::try_from(n)) < length));
                    self.calls.fetch_add(1,Ordering::SeqCst);
                    core::future::pending::<()>().await;
                }
                let result = consume!(self,call,raw,source,scratch,writer,source.$read(scratch).await);
                if self.pending_on == Some(self.calls.load(Ordering::SeqCst)) {
                    assert!(result.is_ok());
                    core::future::pending::<()>().await;
                }
                result
            }
            async fn $download<'a,D:$sink $(+$send)? +'a>(
                &'a self,call:PreparedTransfer<'a>,sink:&'a mut D,scratch:&'a mut [u8],outcome:&'a mut StreamOutcome,
            )->core::result::Result<StreamCompletion,DownloadFailure<(),D::Error>>{
                inspect(self,&call);
                self.calls.fetch_add(1,Ordering::SeqCst);
                let chunks=[self.body];
                let mut source=ok(StreamFixtureSource::new(&chunks));
                $drive(call.policy(),&mut source,sink,scratch,outcome).await.map_err(stream_error)
            }
        }
    };
}

asynchronous!(
    AsyncTransferExecutor,
    upload_prepared,
    AsyncStreamSource,
    read_chunk,
    download_prepared,
    AsyncStreamSink,
    drive_async_stream,
    Send
);
asynchronous!(
    LocalTransferExecutor,
    upload_prepared_local,
    LocalAsyncStreamSource,
    read_chunk_local,
    download_prepared_local,
    LocalAsyncStreamSink,
    drive_local_stream
);

fn approved<'a>(c: Storage<'a>, payload: &'a [u8]) -> Approved<'a, object::Written> {
    ok(
        ok(c.put_object(ok(ObjectKey::new("upload")), payload, Upload::default())).approve(
            Action::PutObject,
            Intent::Write,
            budget(),
        ),
    )
}

#[test]
fn signed_chunked_upload_and_early_reply() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let bytes = [0xff; 9000];
    let expected = ok(Checksum::of(&bytes).base64());
    let head = [("etag", "ok"), ("x-amz-checksum-sha256", expected.as_str())];
    let mut mock = Mock::new(c, 200, &head, b"");
    for (early, failure, expected) in [
        (false, None, None),
        (true, None, Some(Error::DeliveryUnknown)),
        (
            false,
            Some(TransportFailure::not_sent(())),
            Some(Error::NotSent),
        ),
        (
            false,
            Some(TransportFailure::possibly_sent(())),
            Some(Error::DeliveryUnknown),
        ),
    ] {
        mock.early = early;
        mock.failure = failure;
        for encoding in [
            UploadEncoding::Identity,
            UploadEncoding::Chunked {
                variant: StreamingVariant::Signed,
                chunk_size: 8192,
            },
            UploadEncoding::Chunked {
                variant: StreamingVariant::SignedSha256Trailer,
                chunk_size: 8192,
            },
        ] {
            for mode in 0..3 {
                let creds = snapshot(c);
                let mut stream = [1; 19];
                let mut body = [1; ERROR_LIMIT];
                let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
                let args = UploadStream {
                    access: access(&creds),
                    encoding,
                    scratch: &mut stream,
                };
                let scratch = Scratch {
                    body: &mut body,
                    headers: &mut headers,
                };
                let q = ok(c.put_object(
                    ok(ObjectKey::new("upload")),
                    &bytes,
                    Upload {
                        sha256: true,
                        ..Default::default()
                    },
                ));
                let op = ok(q.approve(Action::PutObject, Intent::Write, budget()));
                let r = match mode {
                    0 => op.upload_blocking(&mock, args, scratch),
                    1 => ready(op.upload_async(&mock, args, scratch)),
                    _ => ready(op.upload_local_async(&mock, args, scratch)),
                };
                assert_eq!(r.err(), expected);
                assert!(
                    body.iter()
                        .chain(headers.iter())
                        .chain(stream.iter())
                        .all(|b| *b == 0)
                );
                assert_eq!(
                    creds
                        .reserve_dispatch(ok(c.credential_scope()), OBSERVED)
                        .map(|lease| lease.complete())
                        .is_err(),
                    expected == Some(Error::DeliveryUnknown)
                );
            }
        }
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 36);
}

#[test]
fn encoded_put_is_unsupported_before_stream_dispatch() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let mock = Mock::new(c, 200, &[], b"");
    let creds = snapshot(c);
    let options = Upload {
        properties: object::Properties {
            encoding: Some("gzip"),
            ..Default::default()
        },
        sha256: true,
        ..Default::default()
    };
    for encoding in [
        UploadEncoding::Identity,
        UploadEncoding::Chunked {
            variant: StreamingVariant::Signed,
            chunk_size: 8192,
        },
        UploadEncoding::Chunked {
            variant: StreamingVariant::SignedSha256Trailer,
            chunk_size: 8192,
        },
    ] {
        for mode in 0..3 {
            let q = ok(c.put_object(ok(ObjectKey::new("upload")), b"encoded", options));
            assert_eq!(q.header("content-encoding"), Some("gzip"));
            let op = ok(q.approve(Action::PutObject, Intent::Write, budget()));
            let mut stream = [1; 128];
            let mut body = [1; ERROR_LIMIT];
            let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
            let spec = UploadStream {
                access: access(&creds),
                encoding,
                scratch: &mut stream,
            };
            let scratch = Scratch {
                body: &mut body,
                headers: &mut headers,
            };
            let result = match mode {
                0 => op.upload_blocking(&mock, spec, scratch),
                1 => ready(op.upload_async(&mock, spec, scratch)),
                _ => ready(op.upload_local_async(&mock, spec, scratch)),
            };
            assert_eq!(result.err(), Some(Error::Unsupported));
            assert!(body.iter().chain(&headers).chain(&stream).all(|b| *b == 0));
        }
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
    ok(creds.reserve_dispatch(ok(c.credential_scope()), OBSERVED)).complete();
}

#[test]
fn credential_scope_and_preflight() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let mut other = EndpointStorage::new();
    let peer = ok(Storage::new(
        ok(ProjectId::new(OTHER)),
        Region::FrPar,
        c.address,
        &mut other,
    ));
    let mock = Mock::new(c, 403, XML, b"");
    let send = |creds: &CredentialSnapshot<'_, AccessKeyPair>, payload: &[u8], encoding| {
        let mut bytes = [1; 128];
        let r = approved(c, payload).upload_blocking(
            &mock,
            UploadStream {
                access: access(creds),
                encoding,
                scratch: &mut bytes,
            },
            Scratch {
                body: &mut [1; ERROR_LIMIT],
                headers: &mut [1; MAX_RESPONSE_HEADER_BYTES],
            },
        );
        assert_eq!(bytes, [0; 128]);
        r.err()
    };
    let other = snapshot(peer);
    assert_eq!(
        send(&other, b"x", UploadEncoding::Identity),
        Some(Error::Signing)
    );
    let creds = snapshot(c);
    assert_eq!(
        send(&creds, b"", UploadEncoding::Identity),
        Some(Error::Limit)
    );
    assert_eq!(
        send(
            &creds,
            b"x",
            UploadEncoding::Chunked {
                variant: StreamingVariant::Signed,
                chunk_size: 8191
            }
        ),
        Some(Error::Limit)
    );
    assert_eq!(
        send(
            &creds,
            b"x",
            UploadEncoding::Chunked {
                variant: StreamingVariant::SignedSha256Trailer,
                chunk_size: 8192
            }
        ),
        Some(Error::Unsupported)
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        send(&creds, b"x", UploadEncoding::Identity),
        Some(Error::Service {
            status: 403,
            code: Code::Denied
        })
    );
    assert_eq!(
        send(&creds, b"x", UploadEncoding::Identity),
        Some(Error::Signing)
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn cancellation_clears_scratch_and_closes_an_uncertain_generation() {
    for local in [false, true] {
        for encoding in [
            UploadEncoding::Identity,
            UploadEncoding::Chunked {
                variant: StreamingVariant::Signed,
                chunk_size: 8192,
            },
            UploadEncoding::Chunked {
                variant: StreamingVariant::SignedSha256Trailer,
                chunk_size: 8192,
            },
        ] {
            cancel_upload(local, encoding);
        }
    }
}

fn cancel_upload(local: bool, encoding: UploadEncoding) {
    fn suspend(future: impl Future, poll: bool) {
        if poll {
            assert!(
                pin!(future)
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
    }
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let payload = [0xff; 128];
    let expected = ok(Checksum::of(&payload).base64());
    let head = [("etag", "ok"), ("x-amz-checksum-sha256", expected.as_str())];
    for (poll, partial) in [(false, false), (true, true), (true, false)] {
        let mut mock = Mock::new(c, 200, &head, b"");
        mock.pending = partial;
        mock.pending_on = (!partial).then_some(1);
        let creds = snapshot(c);
        let mut stream = [1; 64];
        let mut body = [1; ERROR_LIMIT];
        let mut headers = [2; MAX_RESPONSE_HEADER_BYTES];
        {
            let args = UploadStream {
                access: access(&creds),
                encoding,
                scratch: &mut stream,
            };
            let scratch = Scratch {
                body: &mut body,
                headers: &mut headers,
            };
            let q = ok(c.put_object(
                ok(ObjectKey::new("upload")),
                &payload,
                Upload {
                    sha256: true,
                    ..Default::default()
                },
            ));
            let op = ok(q.approve(Action::PutObject, Intent::Write, budget()));
            if local {
                suspend(op.upload_local_async(&mock, args, scratch), poll);
            } else {
                suspend(op.upload_async(&mock, args, scratch), poll);
            }
        }
        assert_eq!(mock.calls.load(Ordering::SeqCst), usize::from(poll));
        assert!(
            body.iter()
                .chain(headers.iter())
                .chain(stream.iter())
                .all(|b| *b == 0)
        );
        let result = creds.reserve_dispatch(ok(c.credential_scope()), OBSERVED);
        let rejected = crate::credentials::CredentialError::Attempt(
            cloud_sdk::authentication::CredentialAttemptError::GenerationRejected,
        );
        assert_eq!(
            result.map(|lease| lease.complete()).err(),
            poll.then_some(rejected)
        );
    }
}
