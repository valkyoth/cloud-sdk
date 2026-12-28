use super::*;
use object::*;

mod cancellation;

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

fn buffered(c: Storage<'_>) -> Downloaded {
    let id = ok(Object::current("report"));
    let h = [
        ("etag", "v1"),
        ("content-length", "3"),
        ("content-type", "application/octet-stream"),
    ];
    ok(exchange(
        || c.get_object(id, Read::default(), 3),
        Action::GetObject,
        Intent::Read,
        200,
        &h,
        b"abc",
    ))
    .value
}

#[test]
fn transactional_commit_only_after_verification() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let fetch = || buffered(c);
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
                Ok(budget())
            };
            let mut bytes = [1; ERROR_LIMIT];
            let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
            let scratch = Scratch {
                body: &mut bytes,
                headers: &mut headers,
            };
            let access = producer::access(&creds);
            let result = match mode {
                0 => download.download_blocking(&mock, access, authorize, &mut sink, scratch),
                1 => ready(download.download_async(&mock, access, authorize, &mut sink, scratch)),
                _ => ready(
                    download.download_local_async(&mock, access, authorize, &mut sink, scratch),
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
