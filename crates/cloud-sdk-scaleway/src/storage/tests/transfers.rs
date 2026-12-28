use super::*;
use crate::signing::StreamingVariant;
use object::*;

fn upload_head<S>(
    mock: &Mock<'_>,
    request: TransportRequest<'_>,
    upload: &AuthorizedUpload<'_, S>,
) {
    mock.check(upload.expected, upload.authorization, request);
    assert!(request.body().is_empty());
    assert!(request.headers().get("content-length").is_none());
    let enc = request
        .headers()
        .get("content-encoding")
        .unwrap_or_else(|| unreachable!());
    assert_eq!(enc.value().as_str(), "aws-chunked");
    assert_eq!(upload.policy.kind(), StreamKind::FiniteUpload);
}

macro_rules! consume {
    ($mock:ident,$wire:ident,$raw:ident,$upload:ident,$response:ident,$read:expr) => {{
        upload_head($mock, $wire, &$upload);
        if !$mock.pending {
            let mut n = 0u64;
            loop {
                match $read.map_err(|_| ())? {
                    StreamRead::Chunk(bytes) => {
                        n = n.saturating_add(u64::try_from(bytes).map_err(|_| ())?)
                    }
                    StreamRead::End => break,
                    StreamRead::Wait => return Err(()),
                }
            }
            assert_eq!(StreamFraming::Declared(n), $upload.policy.framing());
        }
        BlockingRawHttpExecutor::execute($mock, $wire, $raw, $response)
    }};
}

impl BlockingRawUploadExecutor for Mock<'_> {
    fn upload<S: BlockingStreamSource>(
        &self,
        wire: TransportRequest<'_>,
        raw: RawResponsePolicy<'_>,
        upload: AuthorizedUpload<'_, S>,
        writer: &mut ResponseWriter<'_>,
    ) -> core::result::Result<(), ()> {
        consume!(
            self,
            wire,
            raw,
            upload,
            writer,
            upload.source.read_chunk(upload.scratch)
        )
    }
}

impl AsyncRawUploadExecutor for Mock<'_> {
    async fn upload<'a, 'b: 'a, S: AsyncStreamSource + Send + 'a>(
        &'a self,
        wire: TransportRequest<'a>,
        raw: RawResponsePolicy<'a>,
        upload: AuthorizedUpload<'a, S>,
        writer: &'a mut ResponseWriter<'b>,
    ) -> core::result::Result<(), ()> {
        consume!(
            self,
            wire,
            raw,
            upload,
            writer,
            upload.source.read_chunk(upload.scratch).await
        )
    }
}

impl LocalRawUploadExecutor for Mock<'_> {
    async fn upload_local<'a, 'b: 'a, S: LocalAsyncStreamSource + 'a>(
        &'a self,
        wire: TransportRequest<'a>,
        raw: RawResponsePolicy<'a>,
        upload: AuthorizedUpload<'a, S>,
        writer: &'a mut ResponseWriter<'b>,
    ) -> core::result::Result<(), ()> {
        consume!(
            self,
            wire,
            raw,
            upload,
            writer,
            upload.source.read_chunk_local(upload.scratch).await
        )
    }
}

#[test]
fn signed_chunked_upload_and_early_reply() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let mut mock = Mock::new(c, 200, &[("etag", "ok")], b"");
    let creds = credentials(c);
    let key = ok(ObjectKey::new("upload"));
    let data = [0xff; 9000];
    for early in [false, true] {
        mock.pending = early;
        for variant in [
            StreamingVariant::Signed,
            StreamingVariant::SignedSha256Trailer,
        ] {
            for mode in 0..3 {
                let mut stream = [1; 19];
                let mut body = [1; ERROR_LIMIT];
                let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
                let args = UploadStream {
                    credentials: &creds,
                    now: NOW,
                    variant,
                    chunk_size: 8192,
                    scratch: &mut stream,
                };
                let scratch = Scratch {
                    body: &mut body,
                    headers: &mut headers,
                };
                let op = ok(ok(c.put_object(key, &data, Upload::default())).approve(
                    Action::PutObject,
                    Intent::Write,
                    budget(),
                ));
                let r = match mode {
                    0 => op.upload_blocking(&mock, args, scratch),
                    1 => ready(op.upload_async(&mock, args, scratch)),
                    _ => ready(op.upload_local_async(&mock, args, scratch)),
                };
                assert_eq!(r.err(), early.then_some(Error::DeliveryUnknown));
                assert!(
                    body.iter()
                        .chain(headers.iter())
                        .chain(stream.iter())
                        .all(|b| *b == 0)
                );
            }
        }
    }
}

#[derive(Default)]
struct Sink {
    tentative: alloc::vec::Vec<u8>,
    committed: bool,
    aborted: bool,
    pending: bool,
}

impl BlockingStreamSink for Sink {
    type Error = ();
    fn write_chunk(&mut self, chunk: &[u8]) -> core::result::Result<usize, ()> {
        self.tentative.push(*chunk.first().ok_or(())?);
        Ok(1)
    }
    fn commit(&mut self) -> core::result::Result<(), ()> {
        self.committed = true;
        Ok(())
    }
    fn abort(&mut self, _: StreamPartialState) {
        self.tentative.clear();
        self.aborted = true;
    }
}

impl AsyncStreamSink for Sink {
    type Error = ();
    async fn write_chunk<'a>(&'a mut self, chunk: &'a [u8]) -> core::result::Result<usize, ()> {
        let r = BlockingStreamSink::write_chunk(self, chunk);
        if self.pending {
            core::future::pending::<()>().await;
        }
        r
    }
    async fn commit(&mut self) -> core::result::Result<(), ()> {
        BlockingStreamSink::commit(self)
    }
    fn abort(&mut self, p: StreamPartialState) {
        BlockingStreamSink::abort(self, p);
    }
}

#[test]
fn transactional_commit_only_after_verification() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let id = ok(Object::current("report"));
    let h = [
        ("etag", "v1"),
        ("content-length", "3"),
        ("content-type", "application/octet-stream"),
    ];
    let fetch = || {
        ok(exchange(
            || c.get_object(id, Read::default(), 3),
            Action::GetObject,
            Intent::Read,
            200,
            &h,
            b"abc",
        ))
        .value
    };
    let good = Checksum::of(b"abc");
    for mode in 0..3 {
        for expected in [&good, &Checksum::of(b"abd")] {
            let mut sink = Sink::default();
            let mut scratch = [1; 2];
            let got = fetch();
            let r = match mode {
                0 => got.commit_blocking(expected, &mut sink, &mut scratch),
                1 => ready(got.commit_async(expected, &mut sink, &mut scratch)),
                _ => ready(got.commit_local_async(expected, &mut sink, &mut scratch)),
            };
            assert_eq!(r.is_ok(), expected == &good);
            assert_eq!(r.is_ok(), sink.committed);
            assert_eq!(sink.tentative, if r.is_ok() { &b"abc"[..] } else { b"" });
            assert_eq!(scratch, [0; 2]);
        }
    }
    let mut sink = Sink {
        pending: true,
        ..Default::default()
    };
    let mut scratch = [1; 2];
    {
        let mut f = pin!(fetch().commit_async(&good, &mut sink, &mut scratch));
        assert!(
            f.as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
    assert!(sink.aborted && !sink.committed && sink.tentative.is_empty());
    assert_eq!(scratch, [0; 2]);
}

#[test]
fn two_ranges_commit_or_rollback() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let id = ok(Object::current("report"));
    let creds = credentials(c);
    let h = [
        ("etag", "v1"),
        ("content-length", "3"),
        ("content-type", "application/octet-stream"),
    ];
    for failure in 0..3 {
        for mode in 0..3 {
            let mut mock = Mock::new(c, 206, &h, b"abc");
            mock.ranges = true;
            let expected = Checksum::of(if failure == 1 { b"abcabd" } else { b"abcabc" });
            let download = RangedDownload {
                client: c,
                object: id,
                etag: ok(ETag::new("v1")),
                length: 6,
                chunk: 3,
                expected: &expected,
                media: &[],
            };
            let mut sink = Sink::default();
            let authorize = |range: Range| {
                if failure == 2 && range.first != 0 {
                    return Err(Error::Consent);
                }
                Ok((budget(), NOW))
            };
            let mut bytes = [1; ERROR_LIMIT];
            let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
            let scratch = Scratch {
                body: &mut bytes,
                headers: &mut headers,
            };
            let result = match mode {
                0 => download.download_blocking(&mock, &creds, authorize, &mut sink, scratch),
                1 => ready(download.download_async(&mock, &creds, authorize, &mut sink, scratch)),
                _ => ready(
                    download.download_local_async(&mock, &creds, authorize, &mut sink, scratch),
                ),
            };
            if failure == 0 {
                ok(result);
                assert!(sink.committed && !sink.aborted);
                assert_eq!(sink.tentative, b"abcabc");
            } else {
                assert!(result.is_err());
                assert!(sink.aborted && !sink.committed && sink.tentative.is_empty());
            }
            assert_eq!(
                mock.calls.load(Ordering::SeqCst),
                if failure == 2 { 1 } else { 2 }
            );
            assert!(bytes.iter().chain(headers.iter()).all(|b| *b == 0));
        }
    }
}
