use super::*;
use alloc::{format, vec, vec::Vec};
use cloud_sdk::transport::{
    AsyncStreamSource, BlockingStreamSource, LocalAsyncStreamSource, StreamRead,
    StreamReplayability,
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("the in-memory signing source must not block"),
    }
}

fn collect(mut source: SignedBody<'_>, width: usize, mode: usize) -> Vec<u8> {
    let mut result = Vec::new();
    let mut buf = vec![0; width];
    assert_eq!(
        BlockingStreamSource::replayability(&source),
        StreamReplayability::NotReplayable
    );
    assert_eq!(
        AsyncStreamSource::replayability(&source),
        StreamReplayability::NotReplayable
    );
    loop {
        let read = match mode {
            0 => BlockingStreamSource::read_chunk(&mut source, &mut buf),
            1 => ready(AsyncStreamSource::read_chunk(&mut source, &mut buf)),
            _ => ready(LocalAsyncStreamSource::read_chunk_local(
                &mut source,
                &mut buf,
            )),
        };
        match ok(read) {
            StreamRead::End => break,
            StreamRead::Chunk(n) if n > 0 && n <= width => {
                result.extend_from_slice(buf.split_at(n).0)
            }
            _ => unreachable!("stream did not make bounded progress"),
        }
    }
    assert_eq!(
        BlockingStreamSource::read_chunk(&mut source, &mut buf),
        Ok(StreamRead::End)
    );
    result
}

#[test]
fn published_aws_seed_and_chunk_signatures() {
    let site = fixture("s3.amazonaws.com", "s3");
    let headers = [ok(RequestHeader::new(
        "x-amz-storage-class",
        "REDUCED_REDUNDANCY",
    ))];
    let body = vec![b'a'; 66560];
    let request = site.prepare(
        Method::Put,
        "/examplebucket/chunkObject.txt",
        &body,
        &headers,
    );
    let mut signed = ok(stream::build(
        request,
        aws::domain(site.origin),
        &aws::example(site.scope),
        NOW,
        StreamingVariant::Signed,
        65536,
    ));
    assert_eq!(signed.encoded_len(), 66824);
    let (head, source) = ok(signed.open(site.origin, NOW));
    assert!(
        header(&head, "authorization")
            .ends_with("4f232c4386841ef735655705268965c44a0e4690baa4adea153f7db9fa80a0a9")
    );
    let expected = format!(
        "10000;chunk-signature=ad80c730a21e5b8d04586a2213dd63b9a0e99e0e2307b0ade35a65485a288648\r\n{}\r\n\
         400;chunk-signature=0055627c9e194cb4542bae2aa5492e3c1575bbb81b612b7d234b86a503ef5497\r\n{}\r\n\
         0;chunk-signature=b6c6ea8a5354eaf15b3cb7646744f4275b71ea724fed81ceb9323e279d449df9\r\n\r\n",
        "a".repeat(65536),
        "a".repeat(1024)
    );
    assert!(collect(source, 53, 0) == expected.as_bytes());
}

#[test]
fn three_mode_parity_with_independent_wire_vectors() {
    let site = fixture(S3, "s3");
    let mut body = vec![b'z'; 16384];
    body.extend_from_slice(b"\0tail\r\n");
    let request = site.prepare(Method::Put, "/stream", &body, &[]);
    for (variant, seed, digest) in [
        (StreamingVariant::Signed, "seed", "wire"),
        (
            StreamingVariant::SignedSha256Trailer,
            "trailer_seed",
            "trailer_wire",
        ),
    ] {
        for (mode, width) in [1, 84, 85, 86, 87, 8192, 17000].into_iter().enumerate() {
            let mut signed = ok(sign_stream(
                request,
                &site.credentials(),
                NOW,
                variant,
                8192,
            ));
            let size = signed.encoded_len();
            assert_eq!(signed.prepared().operation_id(), request.operation_id());
            assert!(signed.expires_at() > NOW);
            assert!(matches!(
                signed.open(endpoint(SNS), NOW),
                Err(SigningError::Scope)
            ));
            let (head, source) = ok(signed.open(site.origin, NOW));
            assert_eq!(header(&head, "content-length"), format!("{size}"));
            assert_eq!(header(&head, "content-encoding"), "aws-chunked");
            assert_eq!(header(&head, "x-amz-decoded-content-length"), "16391");
            assert!(header(&head, "authorization").ends_with(vector(seed)));
            let bytes = collect(source, width, mode % 3);
            assert_eq!(u64::try_from(bytes.len()), Ok(size));
            assert_eq!(ok(crypto::sha256(&bytes)).as_str(), vector(digest));
            assert!(matches!(
                signed.open(site.origin, NOW),
                Err(SigningError::Aborted)
            ));
        }
    }
}

#[test]
fn frame_lengths_are_exact_for_empty_short_and_exact_multiple() {
    let site = fixture(S3, "s3");
    for len in [0, 1, 15, 16, 255, 256, 4095, 4096, 8191, 8192, 8193, 16384] {
        let data = vec![0x42; len];
        let request = site.prepare(Method::Put, "/stream", &data, &[]);
        for variant in [
            StreamingVariant::Signed,
            StreamingVariant::SignedSha256Trailer,
        ] {
            let mut signed = ok(sign_stream(
                request,
                &site.credentials(),
                NOW,
                variant,
                8192,
            ));
            let size = signed.encoded_len();
            let (_, source) = ok(signed.open(site.origin, NOW));
            let wire = collect(source, 17, 0);
            assert_eq!(u64::try_from(wire.len()), Ok(size));
            assert!(wire.ends_with(b"\r\n\r\n"));
            let text = ok(core::str::from_utf8(&wire));
            assert_eq!(
                text.split("\r\n")
                    .filter(|line| line.starts_with("0;chunk-signature="))
                    .count(),
                1
            );
            assert_eq!(
                text.contains("x-amz-trailer-signature:"),
                variant == StreamingVariant::SignedSha256Trailer
            );
        }
    }
}

#[test]
fn zero_output_aborts_and_cancellation_does_not_reopen_the_chain() {
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Put, "/stream", b"part", &[]);
    for chunk_size in [0, 8191, 16_777_217, usize::MAX] {
        assert!(matches!(
            sign_stream(
                request,
                &site.credentials(),
                NOW,
                StreamingVariant::Signed,
                chunk_size
            ),
            Err(SigningError::Limit)
        ));
    }
    for cancel in [true, false] {
        let mut signed = ok(sign_stream(
            request,
            &site.credentials(),
            NOW,
            StreamingVariant::Signed,
            8192,
        ));
        let (_, mut source) = ok(signed.open(site.origin, NOW));
        assert_eq!(
            BlockingStreamSource::read_chunk(&mut source, &mut [0; 1]),
            Ok(StreamRead::Chunk(1))
        );
        if !cancel {
            assert_eq!(
                BlockingStreamSource::read_chunk(&mut source, &mut []),
                Err(SigningError::Limit)
            );
            assert_eq!(
                BlockingStreamSource::read_chunk(&mut source, &mut [0; 1]),
                Err(SigningError::Aborted)
            );
        }
        drop(source);
        assert!(matches!(
            signed.open(site.origin, NOW),
            Err(SigningError::Aborted)
        ));
    }
}

#[test]
fn same_length_substitution_changes_the_body_signature_and_remaining_chain() {
    use alloc::borrow::ToOwned;
    let site = fixture(S3, "s3");
    let sign_body = |first: u8| {
        let mut bytes = vec![b'x'; 8193];
        let Some(head) = bytes.first_mut() else {
            unreachable!()
        };
        *head = first;
        let request = site.prepare(Method::Put, "/stream", &bytes, &[]);
        let signed = ok(sign(request, &site.credentials(), NOW));
        let auth = authorization(&signed, site.origin).to_owned();
        let mut chunks = ok(sign_stream(
            request,
            &site.credentials(),
            NOW,
            StreamingVariant::Signed,
            8192,
        ));
        let (head, source) = ok(chunks.open(site.origin, NOW));
        let seed = header(&head, "authorization").to_owned();
        let wire = collect(source, 128, 0);
        let signatures: Vec<_> = ok(core::str::from_utf8(&wire))
            .split("\r\n")
            .filter_map(|line| line.split_once(";chunk-signature="))
            .map(|(_, signature)| signature.to_owned())
            .collect();
        (auth, seed, signatures)
    };
    let (a, seed, original) = sign_body(b'a');
    let (b, other_seed, changed) = sign_body(b'b');
    assert_ne!(a, b);
    // The seed authenticates the head, not the contents; only the first
    // chunk's data changes, yet the second and zero signatures change too.
    assert_eq!(seed, other_seed);
    assert_eq!(original.len(), 3);
    assert_eq!(changed.len(), 3);
    assert!(
        original
            .iter()
            .zip(changed)
            .all(|(left, right)| left != &right)
    );
}
