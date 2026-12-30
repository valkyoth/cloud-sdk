use super::super::multipart::*;
use super::*;
use alloc::format;
use object::{Condition, ETag, Object, Range, Source, WriteCondition};

const ABC: &str = "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=";
const FIRST: &str = "A6e9UY8+TsrBHy5390N5KLpdgKwLKyalI9kOdii/1Zs=";
const ONE: &str = "T4tCwi3TcptRm6b2jS2nzFstYG0F2u1a1RKMwD5sY1g=-1";
const TWO: &str = "8NEI2YRcrBCIzXx28+cKexCVFA21yMeHf/zZ5g3wdgs=-2";
const ID: &str = "upload+/id=";
const PART: &[(&str, &str)] = &[("etag", "\"part-2\""), ("x-amz-checksum-sha256", ABC)];

fn run<T: Send + Sync>(
    q: Request<'_, T>,
    mode: u8,
    action: Action,
    intent: Intent,
    status: u16,
    headers: &[(&str, &str)],
    wire: &[u8],
) -> Result<T> {
    let mock = Mock::new(q.storage(), status, headers, wire);
    let credentials = credentials(q.storage());
    let mut body = vec![0; q.response_capacity()];
    let mut storage = [0; MAX_RESPONSE_HEADER_BYTES];
    let scratch = Scratch {
        body: &mut body,
        headers: &mut storage,
    };
    let auth = Access::Signed(producer::access(&credentials));
    let op = q.approve_observed(action, intent, budget(), RemoteState::Satisfied)?;
    let result = match mode {
        0 => op.execute_blocking(&mock, auth, scratch),
        1 => ready(op.execute_async(&mock, auth, scratch)),
        _ => ready(op.execute_local_async(&mock, auth, scratch)),
    };
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
    if result.is_ok() {
        coverage::record(action, mode);
    }
    result.map(|r| r.value)
}

fn plan(length: u64) -> Plan {
    ok(Plan::new(
        length,
        MIN_PART_BYTES,
        Checksums::CompositeSha256,
    ))
}

fn create(c: Storage<'_>, mode: u8, plan: Plan, id: &str) -> Session {
    let key = ok(ObjectKey::new("dir/key"));
    let q = ok(c.create_multipart_upload(key, plan, Initiate::default()));
    assert_eq!(q.target(), "/dir/key?uploads");
    let wire = format!(
        "<InitiateMultipartUploadResult><Bucket>fixture-bucket</Bucket><Key>dir/key</Key>
        <UploadId>{id}</UploadId></InitiateMultipartUploadResult>"
    );
    ok(run(
        q,
        mode,
        Action::CreateMultipartUpload,
        Intent::Write,
        200,
        XML,
        wire.as_bytes(),
    ))
}

fn ingest(s: &mut Session, c: Storage<'_>, mode: u8, number: u16) {
    let q = ok(s.upload_part(c, number, b"abc"));
    assert_eq!(
        q.target(),
        format!("/dir/key?partNumber={number}&uploadId=upload%2B%2Fid%3D")
    );
    assert_eq!(q.header("x-amz-checksum-sha256"), Some(ABC));
    let receipt = ok(run(
        q,
        mode,
        Action::UploadPart,
        Intent::Write,
        200,
        PART,
        b"",
    ));
    assert_eq!(receipt.part().number(), number);
    ok(s.record(receipt));
}

fn completed(checksum: &str, count: u16) -> alloc::string::String {
    format!("<CompleteMultipartUploadResult><Location>https://fixture-bucket.s3.fr-par.scw.cloud/dir/key</Location>
        <Bucket>fixture-bucket</Bucket><Key>dir/key</Key><ETag>final-{count}</ETag>
        <ChecksumType>COMPOSITE</ChecksumType><ChecksumSHA256>{checksum}</ChecksumSHA256></CompleteMultipartUploadResult>")
}

#[test]
fn geometry_and_boundaries() {
    let p = ok(Plan::new(
        MAX_OBJECT_BYTES,
        MAX_PART_BYTES,
        Checksums::ContentMd5,
    ));
    assert_eq!(p.count(), 1000);
    assert_eq!(ok(p.range(1000)).last, MAX_OBJECT_BYTES.saturating_sub(1));
    for n in [0, 1001] {
        assert!(p.range(n).is_err());
    }
    for (length, size) in [
        (0, MIN_PART_BYTES),
        (3, 1),
        (MAX_OBJECT_BYTES, MIN_PART_BYTES),
        (MAX_OBJECT_BYTES.saturating_add(1), MAX_PART_BYTES),
        (3, MAX_PART_BYTES.saturating_add(1)),
    ] {
        assert!(Plan::new(length, size, Checksums::ContentMd5).is_err());
    }
}

#[test]
fn copy_then_upload_and_complete_in_all_modes() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    for mode in 0..3 {
        let p = plan(5_000_003);
        let mut s = create(c, mode, p, ID);
        assert!(
            s.complete_multipart_upload(c, WriteCondition::CreateOnly)
                .is_err()
        );
        assert!(s.upload_part(c, 2, b"abc").is_err());
        assert!(s.upload_part(c, 1, b"abc").is_err());
        let src = Source {
            bucket: c,
            object: ok(Object::current("src")),
            condition: Some(Condition::Match(ok(ETag::new("before")))),
        };
        let range = Range {
            first: 7,
            last: 5_000_006,
        };
        let q = ok(s.upload_part_copy(c, 1, src, range));
        assert_eq!(q.header("x-amz-copy-source-range"), Some("bytes=7-5000006"));
        let xml = format!(
            "<CopyPartResult><LastModified>2020-03-25T11:27:33Z</LastModified>
            <ETag>part-1</ETag><ChecksumSHA256>{FIRST}</ChecksumSHA256></CopyPartResult>"
        );
        let receipt = ok(run(
            q,
            mode,
            Action::UploadPartCopy,
            Intent::Write,
            200,
            XML,
            xml.as_bytes(),
        ));
        ok(s.record(receipt));
        assert!(s.upload_part_copy(c, 1, src, range).is_err());
        assert!(
            s.complete_multipart_upload(c, WriteCondition::CreateOnly)
                .is_err()
        );
        ingest(&mut s, c, mode, 2);
        assert_eq!(ok(s.composite()).as_str(), TWO);
        let q = ok(s.complete_multipart_upload(c, WriteCondition::CreateOnly));
        assert_eq!(q.header("if-none-match"), Some("*"));
        assert_eq!(q.header("x-amz-mp-object-size"), Some("5000003"));
        let xml = ok(core::str::from_utf8(q.body()));
        assert!(xml.contains("<PartNumber>2</PartNumber>"));
        assert!(xml.contains(FIRST) && xml.contains(ABC));
        let ack = ok(run(
            q,
            mode,
            Action::CompleteMultipartUpload,
            Intent::Write,
            200,
            XML,
            completed(TWO, 2).as_bytes(),
        ));
        assert_eq!(s.state(), State::CompletionPending);
        let done = ok(s.confirm(ack)).unwrap_or_else(|| unreachable!());
        assert_eq!(done.etag.as_str(), "final-2");
        assert_eq!(s.state(), State::Completed);
        assert!(s.abort_multipart_upload(c).is_err());
    }
}

#[test]
fn resume_tamper_wrong_generation_and_pending_work() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let p = plan(3);
    let mut s = create(c, 0, p, ID);
    let resume = |client: Storage<'_>, id: &str, generation, mac: &[u8; 32], bytes: &[u8]| {
        Session::resume(
            client,
            Resume {
                key: ok(ObjectKey::new("dir/key")),
                upload_id: id,
                generation,
                plan: p,
            },
            mac,
            bytes,
        )
    };
    let mut material = [0; 32];
    let mut guarded = cloud_sdk_sanitization::SecretBuffer::new(&mut material);
    ok(getrandom::fill(guarded.as_mut_slice()));
    let mac = ok(guarded.as_slice().try_into());
    let pending = ok(ok(s.upload_part(c, 1, b"abc")).multipart_checkpoint(mac, 3));
    let bytes = pending.as_bytes();
    let mut restored = ok(resume(c, ID, 3, mac, bytes));
    assert_eq!(restored.state(), State::PartPending);
    assert!(restored.upload_part(c, 1, b"abc").is_err());
    assert!(resume(c, ID, 2, mac, bytes).is_err());
    assert!(resume(c, "forged", 3, mac, bytes).is_err());
    assert!(resume(c, ID, 3, mac, b"short").is_err());
    let mut damaged = bytes.to_vec();
    let Some(last) = damaged.last_mut() else {
        unreachable!("nonempty checkpoint required");
    };
    *last ^= 1;
    assert_ne!(damaged.as_slice(), bytes);
    let bad_payload = resume(c, ID, 3, mac, &damaged);
    assert_eq!(bad_payload.err(), Some(Error::Integrity));
    let mut other = EndpointStorage::new();
    let wrong = ok(Storage::new(
        c.project(),
        Region::NlAms,
        c.address,
        &mut other,
    ));
    assert!(resume(wrong, ID, 3, mac, bytes).is_err());
    let mut s = create(c, 0, p, ID);
    ingest(&mut s, c, 0, 1);
    let open = ok(s.checkpoint(mac, 4));
    let resumed = ok(resume(c, ID, 4, mac, open.as_bytes()));
    assert_eq!(ok(resumed.composite()).as_str(), ONE);
    assert_eq!(resumed.parts().len(), 1);

    *ok(guarded.as_mut_slice().first_mut().ok_or(Error::Input)) ^= 1;
    let wrong_mac = ok(guarded.as_slice().try_into());
    let bad_key = resume(c, ID, 3, wrong_mac, bytes);
    assert_eq!(bad_key.err(), Some(Error::Integrity));
}

fn observed(s: &Session, c: Storage<'_>, mode: u8, match_id: bool) -> ListingResult {
    let inner = if match_id {
        "<Upload><Key>dir/key</Key><UploadId>upload+/id=</UploadId><Initiated>2020-03-25T11:27:33Z</Initiated></Upload>"
    } else {
        ""
    };
    let wire=format!("<ListMultipartUploadsResult><Bucket>fixture-bucket</Bucket><Prefix>dir/key</Prefix>
        <MaxUploads>1000</MaxUploads><IsTruncated>false</IsTruncated>{inner}</ListMultipartUploadsResult>");
    let q = ok(s.reconcile(c, None));
    assert_eq!(q.target(), "/?uploads&prefix=dir%2Fkey");
    ok(run(
        q,
        mode,
        Action::ListMultipartUploads,
        Intent::Read,
        200,
        XML,
        wire.as_bytes(),
    ))
}

#[test]
fn upload_pages_require_a_new_key_or_another_upload_on_the_marked_key() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let page = UploadPage {
        key_marker: Some("item"),
        upload_marker: Some("z"),
        ..Default::default()
    };
    let wire = "<ListMultipartUploadsResult><Bucket>fixture-bucket</Bucket>
        <KeyMarker>item</KeyMarker><UploadIdMarker>z</UploadIdMarker>
        <MaxUploads>1000</MaxUploads><IsTruncated>true</IsTruncated>
        <NextKeyMarker>item</NextKeyMarker><NextUploadIdMarker>a</NextUploadIdMarker>
        <Upload><Key>item</Key><UploadId>a</UploadId>
        <Initiated>2020-03-26T11:27:33Z</Initiated></Upload></ListMultipartUploadsResult>";
    let list = |page, wire: &str| {
        exchange(
            || c.list_multipart_uploads(page),
            Action::ListMultipartUploads,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    assert!(matches!(
        ok(list(page, wire)).value.next,
        Some((k, Some(id))) if k.as_str() == "item" && id.as_str() == "a"
    ));
    for (from, to) in [
        ("<NextKeyMarker>item", "<NextKeyMarker>earlier"),
        ("<Key>item", "<Key>earlier"),
        ("<Key>item", "<Key>later"),
        ("<UploadId>a", "<UploadId>z"),
    ] {
        assert_eq!(
            list(page, &wire.replace(from, to)).err(),
            Some(Error::Response)
        );
    }
    let key_only = UploadPage {
        upload_marker: None,
        ..page
    };
    assert_eq!(
        list(
            key_only,
            &wire.replace("<UploadIdMarker>z</UploadIdMarker>", "")
        )
        .err(),
        Some(Error::Response)
    );
}

#[test]
fn uncertain_completion_and_explicit_abort() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    for mode in 0..3 {
        let mut s = create(c, mode, plan(3), ID);
        ingest(&mut s, c, mode, 1);
        let q = ok(s.complete_multipart_upload(c, WriteCondition::CreateOnly));
        let result = run(
            q,
            mode,
            Action::CompleteMultipartUpload,
            Intent::Write,
            200,
            XML,
            b"<Error><Code>InvalidPart</Code><Message>private</Message></Error>",
        );
        assert_eq!(
            result.err(),
            Some(Error::Service {
                status: 200,
                code: Code::Conflict
            })
        );
        assert_eq!(s.state(), State::CompletionPending);
        assert!(s.abort_multipart_upload(c).is_err());
        assert!(
            s.complete_multipart_upload(c, WriteCondition::CreateOnly)
                .is_err()
        );
        let absent = observed(&s, c, mode, false);
        assert!(s.reopen_after_quiescence(absent).is_err());
        let seen = observed(&s, c, mode, true);
        ok(s.reopen_after_quiescence(seen));
        let q = ok(s.abort_multipart_upload(c));
        let ack = ok(run(
            q,
            mode,
            Action::AbortMultipartUpload,
            Intent::Destroy,
            204,
            &[],
            b"",
        ));
        assert!(ok(s.confirm(ack)).is_none());
        assert_eq!(s.state(), State::Aborted);
        assert!(s.abort_multipart_upload(c).is_err());
    }
}

#[test]
fn stale_part_and_foreign_receipts_are_rejected() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let mut s = create(c, 0, plan(3), ID);
    let mut other = create(c, 0, plan(3), "other");
    let run_part = |s: &mut Session| {
        ok(run(
            ok(s.upload_part(c, 1, b"abc")),
            0,
            Action::UploadPart,
            Intent::Write,
            200,
            PART,
            b"",
        ))
    };
    let first = run_part(&mut s);
    let foreign = run_part(&mut other);
    assert!(s.record(foreign).is_err());
    let proof = observed(&s, c, 0, true);
    ok(s.reopen_after_quiescence(proof));
    let replace = ok(s.upload_part(c, 1, b"abc"));
    let current = ok(run(
        replace,
        0,
        Action::UploadPart,
        Intent::Destroy,
        200,
        PART,
        b"",
    ));
    assert!(s.record(first).is_err());
    ok(s.record(current));
    assert!(
        other
            .record(ok(run(
                ok(create(c, 0, plan(3), "third").upload_part(c, 1, b"abc")),
                0,
                Action::UploadPart,
                Intent::Write,
                200,
                PART,
                b""
            )))
            .is_err()
    );
}

#[test]
fn wrong_multipart_response_never_finalizes() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    for response in [
        completed(TWO, 1),
        completed(ONE, 2),
        completed(ONE, 1).replace(
            "https://fixture-bucket.s3.fr-par.scw.cloud",
            "https://elsewhere.invalid",
        ),
        completed(ONE, 1).replace("<Bucket>fixture-bucket", "<Bucket>elsewhere"),
        completed(ONE, 1).replace("<Key>dir/key", "<Key>other"),
        completed(ONE, 1).replace("<ChecksumType>COMPOSITE", "<ChecksumType>FULL_OBJECT"),
    ] {
        let mut s = create(c, 0, plan(3), ID);
        ingest(&mut s, c, 0, 1);
        let q = ok(s.complete_multipart_upload(c, WriteCondition::CreateOnly));
        assert!(
            run(
                q,
                0,
                Action::CompleteMultipartUpload,
                Intent::Write,
                200,
                XML,
                response.as_bytes()
            )
            .is_err()
        );
        assert_eq!(s.state(), State::CompletionPending);
    }
}

#[test]
fn signed_sha256_trailer_and_bad_echo() {
    use crate::signing::StreamingVariant;
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let creds = producer::snapshot(c);
    for good in [true, false] {
        let mut s = create(c, 0, plan(3), ID);
        let headers = [
            ("etag", "abc"),
            ("x-amz-checksum-sha256", if good { ABC } else { FIRST }),
        ];
        let mock = Mock::new(c, 200, &headers, b"");
        let request = ok(s.upload_part(c, 1, b"abc"));
        let approved = ok(request.approve(Action::UploadPart, Intent::Write, budget()));
        let mut stream = [1; 128];
        let spec = UploadStream {
            access: producer::access(&creds),
            encoding: UploadEncoding::Chunked {
                variant: StreamingVariant::SignedSha256Trailer,
                chunk_size: 8192,
            },
            scratch: &mut stream,
        };
        let scratch = Scratch {
            body: &mut [1; ERROR_LIMIT],
            headers: &mut [1; MAX_RESPONSE_HEADER_BYTES],
        };
        let result = approved.upload_blocking(&mock, spec, scratch);
        if good {
            ok(s.record(ok(result).value));
            assert_eq!(ok(s.composite()).as_str(), ONE);
        } else {
            assert_eq!(result.err(), Some(Error::Integrity));
            assert_eq!(s.state(), State::PartPending);
        }
        assert_eq!(stream, [0; 128]);
    }
}

pub(super) fn exercise() {
    copy_then_upload_and_complete_in_all_modes();
    uncertain_completion_and_explicit_abort();
}
