use super::*;

const START: &str = "/v2/team/app/blobs/uploads/";
const OCTETS: &str = "application/octet-stream";

#[test]
pub(super) fn signed_state_rotation_inclusive_range_and_whole_upload_digest() {
    let first = format!("{START}{ID}?_state=first%3D");
    let absolute = format!("https://{HOST}{first}");
    let next = format!("{START}{ID}?_state=second");
    let close = format!("{next}&digest={}", SHA.replace(':', "%3A"));
    let final_location = format!("https://{HOST}/v2/team/app/blobs/{SHA}");
    let created = [
        ("Location", absolute.as_str()),
        ("OCI-Chunk-Min-Length", "2"),
        ("Docker-Upload-UUID", ID),
    ];
    let advanced = [("Location", next.as_str()), ("Range", "0-1")];
    let published = [
        ("Location", final_location.as_str()),
        ("Docker-Content-Digest", SHA),
    ];
    let patch = [("Content-Type", OCTETS), ("Content-Range", "0-1")];
    let put = [("Content-Type", OCTETS), ("Content-Range", "2-2")];
    let steps = [
        Step::new(Method::Post, START, 202).output(b"", &created),
        Step::new(Method::Patch, &first, 202)
            .input(b"ab", &patch)
            .output(b"", &advanced),
        Step::new(Method::Put, &close, 201)
            .input(b"c", &put)
            .output(b"", &published),
    ];
    let blob = valid(Blob::of(b"abc"));
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        let write = valid(client.start_upload(blob));
        let upload = valid(mode.run(write.confirm_mutation_and_cost(approval())));
        assert_eq!(upload.repository(), repository());
        assert_eq!(upload.offset(), 0);
        assert_eq!(upload.minimum_chunk_bytes(), 2);
        assert!(!format!("{upload:?}").contains("first"));
        let mut reusable = *b"ab";
        let chunk =
            valid(client.append_chunk(upload, &reusable)).confirm_mutation_and_cost(approval());
        assert!(!format!("{chunk:?}").contains("_state"));
        let upload = valid(mode.run(chunk));
        assert_eq!(upload.offset(), 2);
        assert_eq!(upload.minimum_chunk_bytes(), 2);
        reusable.fill(b'c');
        let last = valid(reusable.first_chunk::<1>().ok_or(()));
        let close = valid(client.finish_upload(upload, last));
        assert_eq!(
            valid(mode.run(close.confirm_mutation_and_cost(approval()))),
            blob
        );
        adapter.complete();
    }
}

fn check_patch_minimum(hint: &str, check: impl Fn(Result<Upload<'_>, Failure>)) {
    let session = format!("{START}{ID}");
    let blob = valid(Blob::of(b"abcdef"));
    let fields = [("Content-Type", OCTETS), ("Content-Range", "0-1")];
    let headers = [
        ("Location", session.as_str()),
        ("Range", "0-1"),
        ("OCI-Chunk-Min-Length", hint),
    ];
    let steps = [Step::new(Method::Patch, &session, 202)
        .input(b"ab", &fields)
        .output(b"", &headers)];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        let upload = valid(Upload::start(repository(), blob, &session, Some(2)));
        let write = valid(client.append_chunk(upload, b"ab"));
        check(mode.run(write.confirm_mutation_and_cost(approval())));
        adapter.complete();
    }
}

#[test]
fn patch_acknowledgment_preserves_the_strictest_chunk_minimum() {
    let offline = Fixture::new(&[]);
    let client = offline.client();
    for (hint, minimum, short) in [
        ("3", 3, b"cd".as_slice()),
        ("2", 2, b"c".as_slice()),
        ("1", 2, b"c".as_slice()),
    ] {
        check_patch_minimum(hint, |result| {
            let upload = valid(result);
            assert_eq!(upload.offset(), 2);
            assert_eq!(upload.minimum_chunk_bytes(), minimum);
            assert_eq!(invalid(client.append_chunk(upload, short)), Error::Range);
        });
    }
    offline.complete();
}

#[test]
fn patch_acknowledgment_rejects_invalid_chunk_minimums() {
    for (hint, reason) in [
        ("0", Error::Range),
        ("bad", Error::Header),
        ("18446744073709551616", Error::Header),
    ] {
        check_patch_minimum(hint, |result| {
            let failure = invalid(result);
            assert_eq!(*failure.error(), reason);
            assert_eq!(failure.observed_status(), Some(StatusCode::ACCEPTED));
        });
    }
}

#[test]
fn final_patch_below_minimum_then_empty_put() {
    let session = format!("{START}{ID}");
    let close = format!("{session}?digest={}", SHA.replace(':', "%3A"));
    let location = format!("/v2/team/app/blobs/{SHA}");
    let updated = [("Location", session.as_str()), ("Range", "0-2")];
    let published = [("Location", location.as_str())];
    let patch = [("Content-Type", OCTETS), ("Content-Range", "0-2")];
    let steps = [
        Step::new(Method::Patch, &session, 202)
            .input(b"abc", &patch)
            .output(b"", &updated),
        Step::new(Method::Put, &close, 201).output(b"", &published),
    ];
    let adapter = Fixture::new(&steps);
    let client = adapter.client();
    let blob = valid(Blob::of(b"abc"));
    let upload = valid(Upload::start(repository(), blob, &session, Some(4)));
    let write = valid(client.append_chunk(upload, b"abc"));
    let upload = valid(
        write
            .confirm_mutation_and_cost(approval())
            .execute_blocking(Access::anonymous()),
    );
    let write = valid(client.finish_upload(upload, b""));
    assert_eq!(
        valid(
            write
                .confirm_mutation_and_cost(approval())
                .execute_blocking(Access::anonymous())
        ),
        blob
    );
    adapter.complete();
}

#[test]
fn local_errors_never_dispatch_or_relabel_progress() {
    let session = format!("{START}{ID}");
    let blob = valid(Blob::of(b"abc"));
    let upload = || valid(Upload::start(repository(), blob, &session, Some(2)));
    let adapter = Fixture::new(&[]);
    let client = adapter.client();
    assert_eq!(invalid(client.append_chunk(upload(), b"")), Error::Range);
    assert_eq!(invalid(client.append_chunk(upload(), b"a")), Error::Range);
    assert_eq!(invalid(client.append_chunk(upload(), b"abcd")), Error::Size);
    assert_eq!(
        invalid(client.append_chunk(upload(), b"xyz")),
        Error::DigestMismatch
    );
    assert_eq!(invalid(client.finish_upload(upload(), b"")), Error::Size);
    assert_eq!(
        invalid(client.finish_upload(upload(), b"xyz")),
        Error::DigestMismatch
    );
    for (project, name) in [(OTHER, NAME), (PROJECT, "team/other")] {
        let repo = valid(Repository::new(
            valid(ProjectId::new(project)),
            Region::FrPar,
            name,
        ));
        let another = valid(Client::new(repo, &adapter));
        assert_eq!(
            invalid(another.append_chunk(upload(), b"ab")),
            Error::Binding
        );
    }
    adapter.complete();
}

#[test]
fn partial_or_inconsistent_acknowledgment_never_advances() {
    let session = format!("{START}{ID}");
    let other = format!("{START}{OTHER}");
    let blob = valid(Blob::of(b"abc"));
    let patch = [("Content-Type", OCTETS), ("Content-Range", "0-1")];
    for (location, range, error) in [
        (&session, "0-0", Error::Range),
        (&session, "0-2", Error::Range),
        (&session, "1-1", Error::Range),
        (&session, "0-18446744073709551615", Error::Range),
        (&session, "0-01", Error::Range),
        (&other, "0-1", Error::Location),
    ] {
        let headers = [("Location", location.as_str()), ("Range", range)];
        let steps = [Step::new(Method::Patch, &session, 202)
            .input(b"ab", &patch)
            .output(b"", &headers)];
        let adapter = Fixture::new(&steps);
        let upload = valid(Upload::start(repository(), blob, &session, None));
        let write = valid(adapter.client().append_chunk(upload, b"ab"));
        let failure = invalid(
            write
                .confirm_mutation_and_cost(approval())
                .execute_blocking(Access::anonymous()),
        );
        assert_eq!(*failure.error(), error);
        assert_eq!(failure.observed_status(), Some(StatusCode::ACCEPTED));
        adapter.complete();
    }
}

#[test]
fn no_implicit_recovery_on_416_or_partial_send() {
    let path = format!("{START}{ID}");
    let blob = valid(Blob::of(b"abc"));
    let fields = [("Content-Type", OCTETS), ("Content-Range", "0-0")];
    let mut fail = Step::new(Method::Patch, &path, 202).input(b"a", &fields);
    fail.fail = Some(TransportFailure::possibly_sent(()));
    let steps = [
        Step::new(Method::Patch, &path, 416).input(b"a", &fields),
        fail,
    ];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        for phase in [DeliveryPhase::ResponseStarted, DeliveryPhase::PossiblySent] {
            let upload = valid(Upload::start(repository(), blob, &path, None));
            let write = valid(client.append_chunk(upload, b"a"));
            let failure = invalid(mode.run(write.confirm_mutation_and_cost(approval())));
            assert_eq!(failure.phase(), phase);
        }
        adapter.complete();
    }
}

#[test]
fn deny_server_selected_operation_repository_or_origin() {
    let path = format!("{START}{ID}");
    for value in [
        format!("https://other.invalid{path}"),
        format!("http://{HOST}{path}"),
        format!("https://{HOST}:443{path}"),
        format!("https://{HOST}@other.invalid{path}"),
        format!("/v2/team/other/blobs/uploads/{ID}"),
        format!("{path}?mount={SHA}&from=other"),
        format!("{path}?digest=abc"),
        format!("{path}?_state=a&_state=b"),
        format!("{path}?_state=a%26from%3Db"),
        format!("{path}#fragment"),
        format!("{path}/extra"),
        format!("{START}not-a-uuid"),
        format!("{START}00000000-0000-0000-0000-000000000000"),
    ] {
        let fields = [("Location", value.as_str())];
        let steps = [Step::new(Method::Post, START, 202).output(b"", &fields)];
        let adapter = Fixture::new(&steps);
        let start = valid(adapter.client().start_upload(valid(Blob::of(b"abc"))));
        let failure = invalid(
            start
                .confirm_mutation_and_cost(approval())
                .execute_blocking(Access::anonymous()),
        );
        assert_eq!(*failure.error(), Error::Location);
        adapter.complete();
    }
}

#[test]
fn empty_blob_close_requires_its_own_pullable_location_and_matching_digest() {
    let blob = valid(Blob::of(b""));
    let session = format!("{START}{ID}");
    let target = format!(
        "{session}?digest={}",
        blob.digest.to_string().replace(':', "%3A")
    );
    let location = format!("/v2/team/app/blobs/{}", blob.digest);
    let ok = [("Location", location.as_str())];
    let wrong = [
        ("Location", location.as_str()),
        ("Docker-Content-Digest", SHA),
    ];
    let elsewhere = format!("/v2/team/another/blobs/{}", blob.digest);
    let other = [("Location", elsewhere.as_str())];
    let steps = [
        Step::new(Method::Put, &target, 201),
        Step::new(Method::Put, &target, 201).output(b"", &other),
        Step::new(Method::Put, &target, 201).output(b"", &wrong),
        Step::new(Method::Put, &target, 201).output(b"", &ok),
    ];
    let adapter = Fixture::new(&steps);
    let client = adapter.client();
    let close = || {
        let session = valid(Upload::start(repository(), blob, &session, None));
        valid(client.finish_upload(session, b""))
            .confirm_mutation_and_cost(approval())
            .execute_blocking(Access::anonymous())
    };
    for expected in [Error::Location, Error::Location, Error::DigestMismatch] {
        let error = invalid(close());
        assert_eq!(*error.error(), expected);
        assert_eq!(error.observed_status(), Some(StatusCode::CREATED));
    }
    assert_eq!(valid(close()), blob);
    adapter.complete();
}

#[test]
fn unsupported_size_and_zero_minimum_are_rejected() {
    let adapter = Fixture::new(&[]);
    let client = adapter.client();
    let blob = Blob {
        size: u64::MAX,
        digest: Digest::of(b""),
    };
    assert_eq!(invalid(client.start_upload(blob)), Error::Limit);
    let blob = valid(Blob::of(b"abc"));
    let path = format!("{START}{ID}");
    assert_eq!(
        invalid(Upload::start(repository(), blob, &path, Some(0))),
        Error::Range
    );
    adapter.complete();
}

#[test]
fn large_minimum_preserves_the_session_for_streamed_patches() {
    let buffered = valid(u64::try_from(MAX_UPLOAD_CHUNK_BYTES));
    let minimum = buffered.saturating_add(1);
    let blob = Blob {
        size: minimum.saturating_add(1),
        digest: Digest::of(b"fixture"),
    };
    let path = format!("{START}{ID}");
    let hint = minimum.to_string();
    let fields = [
        ("Location", path.as_str()),
        ("OCI-Chunk-Min-Length", hint.as_str()),
    ];
    let steps = [Step::new(Method::Post, START, 202).output(b"", &fields)];
    let limits = valid(StreamLimits::new(minimum, 1024, 16384, 32768, 0));
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        let start = valid(client.start_upload(blob));
        let upload = valid(mode.run(start.confirm_mutation_and_cost(approval())));
        assert_eq!(upload.minimum_chunk_bytes(), minimum);
        let mut source = super::stream::Source(None);
        let patch = valid(client.append_stream(upload, minimum, &mut source, limits));
        assert_eq!(patch.operation(), Operation::AppendChunk);
        let upload = valid(Upload::start(repository(), blob, &path, Some(minimum)));
        assert_eq!(
            invalid(client.append_stream(upload, buffered, &mut source, limits)),
            Error::Range
        );
        adapter.complete();
    }
}
