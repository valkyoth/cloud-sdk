use super::stream::{Sink, Source};
use super::*;
use cloud_sdk_sanitization::SecretBuffer;

mod cancellation;
mod cost;

fn access<'a>(audience: &'a mut [u8], field: &'a mut [u8]) -> Access<'a> {
    let scope = valid(repository().destination().authentication(audience)).scope();
    Access::staged(scope, SecretBuffer::new(field))
}

impl Mode {
    fn stream<R: Send>(
        self,
        call: StreamCall<'_, '_, Fixture<'_>, Source<'_>, R>,
    ) -> Result<R, Failure> {
        let mut audience = [0; 512];
        let mut field = *b"Bearer fixture";
        let auth = access(&mut audience, &mut field);
        let mut scratch = [0xff; 8];
        let result = match self {
            Self::Blocking => call.execute_blocking(auth, &mut scratch),
            Self::Send => send(call.execute_async(auth, &mut scratch)),
            Self::Local => ready(call.execute_local_async(auth, &mut scratch)),
        };
        assert_eq!(field, [0; 14]);
        assert_eq!(scratch, [0; 8]);
        result
    }
}

fn limits() -> StreamLimits {
    valid(StreamLimits::new(8, 8, 8, 32, 1))
}

#[test]
fn scoped_login_and_full_c10_push_pull_in_all_modes() {
    let start = "/v2/team/app/blobs/uploads/";
    let session = format!("{start}{ID}");
    let target = format!("{session}?digest={}", SHA.replace(':', "%3A"));
    let location = format!("/v2/team/app/blobs/{SHA}");
    let created = [("Location", session.as_str())];
    let updated = [("Location", session.as_str()), ("Range", "0-1")];
    let published = [
        ("Location", location.as_str()),
        ("Docker-Content-Digest", SHA),
    ];
    let patch = [
        ("Content-Type", "application/octet-stream"),
        ("Content-Range", "0-1"),
    ];
    let put = [
        ("Content-Type", "application/octet-stream"),
        ("Content-Range", "2-2"),
    ];
    let steps = [
        Step::new(Method::Post, start, 202).output(&[], &created),
        Step::new(Method::Patch, &session, 202)
            .input(b"ab", &patch)
            .output(&[], &updated),
        Step::new(Method::Put, &target, 201)
            .input(b"c", &put)
            .output(&[], &published),
    ];
    let blob = valid(Blob::of(b"abc"));
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let client = adapter.client();
        let mut audience = [0; 512];
        let mut field = *b"Basic bm9sb2dpbjpmaXh0dXJl";
        let auth = access(&mut audience, &mut field);
        let call = valid(client.start_upload(blob)).confirm_mutation_and_cost(approval());
        let upload = valid(match mode {
            Mode::Blocking => call.execute_blocking(auth),
            Mode::Send => send(call.execute_async(auth)),
            Mode::Local => ready(call.execute_local_async(auth)),
        });
        assert!(field.iter().all(|b| *b == 0));
        let mut first = Source(Some(b"ab"));
        let append = valid(client.append_stream(upload, 2, &mut first, limits()));
        assert_eq!(append.operation(), Operation::AppendChunk);
        assert_eq!(append.policy().framing(), StreamFraming::Declared(2));
        let upload = valid(mode.stream(append.confirm_mutation_and_cost(approval())));
        assert_eq!(upload.offset(), 2);
        let mut last = Source(Some(b"c"));
        let close = valid(client.finish_stream(upload, &mut last, limits()));
        assert_eq!(close.repository(), repository());
        assert_eq!(
            valid(mode.stream(close.confirm_mutation_and_cost(approval()))),
            blob
        );
        let download = valid(Download::new(repository(), blob, limits()));
        let mut field = *b"Bearer fixture";
        let auth = access(&mut audience, &mut field);
        let mut scratch = [0xff; 8];
        let mut outcome = StreamOutcome::new();
        let mut sink = Sink::default();
        valid(match mode {
            Mode::Blocking => {
                download.execute_blocking(&adapter, auth, &mut sink, &mut scratch, &mut outcome)
            }
            Mode::Send => {
                send(download.execute_async(&adapter, auth, &mut sink, &mut scratch, &mut outcome))
            }
            Mode::Local => ready(download.execute_local_async(
                &adapter,
                auth,
                &mut sink,
                &mut scratch,
                &mut outcome,
            )),
        });
        assert!(sink.committed);
        assert_eq!(sink.accepted, 3);
        assert_eq!(field, [0; 14]);
        assert_eq!(scratch, [0; 8]);
        adapter.complete();
    }
}

#[test]
fn no_commit_after_invalid_source_length_or_digest() {
    let adapter = Fixture::new(&[]);
    let client = adapter.client();
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    let blob = valid(Blob::of(b"abc"));
    for mode in MODES {
        for (bytes, expected) in [
            (b"ab".as_slice(), Error::Size),
            (b"abcd", Error::Size),
            (b"xyz", Error::DigestMismatch),
        ] {
            let upload = valid(Upload::start(repository(), blob, &path, None));
            let mut source = Source(Some(bytes));
            let call = valid(client.finish_stream(upload, &mut source, limits()));
            let failure = invalid(mode.stream(call.confirm_mutation_and_cost(approval())));
            assert_eq!(failure.phase(), DeliveryPhase::PossiblySent);
            assert_eq!(*failure.error(), expected);
        }
    }
    adapter.complete();
}

#[test]
fn invalid_login_family_or_basic_username_is_not_dispatched() {
    let adapter = Fixture::new(&[]);
    for field in [
        b"Basic Zml4dHVyZTph".as_slice(),
        b"Basic !",
        b"Basic bm9sb2dpbjo=",
        b"Token fixture",
    ] {
        let mut bytes = field.to_vec();
        let mut audience = [0; 512];
        let auth = access(&mut audience, &mut bytes);
        let failure = invalid(valid(adapter.client().check()).execute_blocking(auth));
        assert_eq!(*failure.error(), Error::Binding);
        assert_eq!(failure.phase(), DeliveryPhase::NotSent);
        assert!(bytes.iter().all(|b| *b == 0));
    }
    adapter.complete();
}
