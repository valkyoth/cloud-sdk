use super::stream::Sink;
use super::*;
use crate::credentials::{BearerToken, Credentials, ProductToken};
use cloud_sdk::authentication::{
    CredentialAttemptStatus::{Open, Rejected},
    CredentialLifetime, CredentialTimestamp,
};

fn now() -> CredentialTimestamp {
    CredentialTimestamp::from_seconds(1)
}

fn bearer() -> BearerToken {
    let mut raw = *b"fixture";
    let token = valid(BearerToken::from_mut_bytes(&mut raw));
    assert_eq!(raw, [0; 7]);
    token
}

fn lifetime() -> Option<CredentialLifetime> {
    Some(valid(CredentialLifetime::from_expires_in(now(), 60, 2)))
}

impl Mode {
    fn logged_in<R: Send>(
        self,
        call: Call<'_, '_, Fixture<'_>, R>,
        access: Access<'_>,
    ) -> Result<R, Failure> {
        match self {
            Self::Blocking => call.execute_blocking(access),
            Self::Send => send(call.execute_async(access)),
            Self::Local => ready(call.execute_local_async(access)),
        }
    }
}

#[test]
fn scoped_snapshots_encode_on_dispatch_for_basic_push_and_bearer_pull() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let mut raw = *b"fixture";
    let owner = valid(Credentials::new(
        scope,
        valid(ProductToken::from_mut_bytes(&mut raw)),
        None,
        now(),
    ));
    assert_eq!(raw, [0; 7]);
    let password = valid(owner.snapshot(scope, now()));
    let pulls = valid(Credentials::new(scope, bearer(), lifetime(), now()));
    let token = valid(pulls.snapshot(scope, now()));
    let path = "/v2/team/app/blobs/uploads/";
    let location = format!("{path}{ID}");
    let created = [("Location", location.as_str())];
    let operations = [
        Step::new(Method::Post, path, 202).output(&[], &created),
        Step::new(Method::Get, "/v2/", 200).output(b"{}", &[("Content-Type", "application/json")]),
    ];
    let blob = valid(Blob::of(b"abc"));
    for mode in MODES {
        let adapter = Fixture::new(&operations);
        let auth = Access::basic(repo, Operation::StartUpload, &password, &now);
        assert_eq!(format!("{auth:?}"), "Access([redacted])");
        let client = adapter.client();
        let write = valid(client.start_upload(blob)).confirm_mutation_and_cost(approval());
        let upload = valid(mode.logged_in(write, auth));
        assert_eq!(upload.repository(), repo);
        assert_eq!(upload.offset(), 0);
        let pull = || Access::bearer(repo, Operation::GetBlob, &token, &now);
        valid(mode.logged_in(
            valid(client.check()),
            Access::bearer(repo, Operation::Check, &token, &now),
        ));
        let download = valid(Download::new(
            repo,
            blob,
            valid(StreamLimits::new(8, 8, 8, 32, 1)),
        ));
        let mut outcome = StreamOutcome::new();
        let mut sink = Sink::default();
        let mut scratch = [0xff; 8];
        valid(match mode {
            Mode::Blocking => {
                download.execute_blocking(&adapter, pull(), &mut sink, &mut scratch, &mut outcome)
            }
            Mode::Send => send(download.execute_async(
                &adapter,
                pull(),
                &mut sink,
                &mut scratch,
                &mut outcome,
            )),
            Mode::Local => ready(download.execute_local_async(
                &adapter,
                pull(),
                &mut sink,
                &mut scratch,
                &mut outcome,
            )),
        });
        assert!(sink.committed);
        assert_eq!(sink.accepted, 3);
        assert_eq!(scratch, [0; 8]);
        assert_eq!(owner.status(), (password.generation(), Open));
        assert_eq!(pulls.status(), (token.generation(), Open));
        adapter.complete();
    }
}

#[test]
fn mismatched_expired_rotated_and_oversized_logins_never_send() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let other = valid(Repository::new(
        valid(ProjectId::new(PROJECT)),
        Region::FrPar,
        "team/other",
    ));
    let adapter = Fixture::new(&[]);
    fn attempt(mode: Mode, adapter: &Fixture<'_>, access: Access<'_>) {
        let failure = invalid(mode.logged_in(valid(adapter.client().check()), access));
        assert_eq!(failure.delivery_phase(), DeliveryPhase::NotSent);
    }
    for mode in MODES {
        let mut owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
        let token = valid(owner.snapshot(scope, now()));
        attempt(
            mode,
            &adapter,
            Access::bearer(other, Operation::Check, &token, &now),
        );
        attempt(
            mode,
            &adapter,
            Access::bearer(repo, Operation::GetBlob, &token, &now),
        );
        let next = valid(owner.rotate(bearer(), lifetime(), now()));
        attempt(
            mode,
            &adapter,
            Access::bearer(repo, Operation::Check, &token, &now),
        );
        assert_eq!(owner.status(), (next, Open));
        let current = valid(owner.snapshot(scope, now()));
        attempt(
            mode,
            &adapter,
            Access::bearer(repo, Operation::Check, &current, &|| {
                CredentialTimestamp::from_seconds(61)
            }),
        );
        assert_eq!(owner.status(), (next, Open));

        let mut different = [0; 512];
        let elsewhere = valid(Repository::new(
            valid(ProjectId::new(OTHER)),
            Region::FrPar,
            NAME,
        ));
        let other_scope =
            valid(valid(elsewhere.destination().authentication(&mut different)).credential_scope());
        let owner = valid(Credentials::new(other_scope, bearer(), lifetime(), now()));
        let other_token = valid(owner.snapshot(other_scope, now()));
        attempt(
            mode,
            &adapter,
            Access::bearer(repo, Operation::Check, &other_token, &now),
        );

        let mut long = [b'z'; MAX_HEADER_VALUE_BYTES];
        let owner = valid(Credentials::new(
            scope,
            valid(ProductToken::from_mut_bytes(&mut long)),
            None,
            now(),
        ));
        let oversized = valid(owner.snapshot(scope, now()));
        attempt(
            mode,
            &adapter,
            Access::basic(repo, Operation::Check, &oversized, &now),
        );
        valid(oversized.reserve_dispatch(scope, now())).complete();
    }
    adapter.complete();
}

#[test]
fn generation_lifetime_matches_observed_delivery() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    for mode in MODES {
        for (error, state) in [
            (TransportFailure::not_sent(()), Open),
            (TransportFailure::possibly_sent(()), Rejected),
            (TransportFailure::response_started(()), Rejected),
            (
                TransportFailure::response_started_with_status(
                    valid(StatusCode::new(401).ok_or(())),
                    (),
                ),
                Rejected,
            ),
            (
                TransportFailure::response_started_with_status(
                    valid(StatusCode::new(403).ok_or(())),
                    (),
                ),
                Rejected,
            ),
            (
                TransportFailure::response_started_with_status(
                    valid(StatusCode::new(503).ok_or(())),
                    (),
                ),
                Open,
            ),
        ] {
            let owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
            let token = valid(owner.snapshot(scope, now()));
            let mut step = Step::new(Method::Get, "/v2/", 200);
            step.fail = Some(error);
            let steps = [step];
            let adapter = Fixture::new(&steps);
            let result = mode.logged_in(
                valid(adapter.client().check()),
                Access::bearer(repo, Operation::Check, &token, &now),
            );
            let failure = invalid(result);
            assert_eq!(failure.delivery_phase(), error.delivery_phase());
            assert_eq!(failure.observed_status(), error.observed_status());
            assert_eq!(owner.status(), (token.generation(), state));
            adapter.complete();
        }
    }
}

#[test]
fn login_is_reserved_only_when_polled_and_pending_cancellation_rejects_it() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let mut adapter = Fixture::new(&[]);
    adapter.wait_before_download = true;
    let download = valid(Download::new(
        repo,
        valid(Blob::of(b"abc")),
        valid(StreamLimits::new(8, 8, 8, 32, 1)),
    ));
    for local in [false, true] {
        for poll in [false, true] {
            let mut sink = Sink::default();
            let mut outcome = StreamOutcome::new();
            let mut scratch = [0xff; 8];
            let owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
            let token = valid(owner.snapshot(scope, now()));
            let access = Access::bearer(repo, Operation::GetBlob, &token, &now);
            let stop = |future: core::pin::Pin<&mut dyn Future<Output = _>>| {
                if poll {
                    assert!(
                        future
                            .poll(&mut Context::from_waker(Waker::noop()))
                            .is_pending()
                    );
                    assert!(token.reserve_dispatch(scope, now()).is_err());
                }
            };
            if local {
                stop(pin!(download.execute_local_async(
                    &adapter,
                    access,
                    &mut sink,
                    &mut scratch,
                    &mut outcome
                )));
            } else {
                stop(pin!(download.execute_async(
                    &adapter,
                    access,
                    &mut sink,
                    &mut scratch,
                    &mut outcome
                )));
            }
            assert_eq!(
                owner.status(),
                (token.generation(), if poll { Rejected } else { Open })
            );
            assert_eq!(scratch, [0; 8]);
            assert!(!sink.committed);
        }
    }
    assert_eq!(adapter.transfers.load(Ordering::Relaxed), 2);
    adapter.complete();
}

#[test]
fn challenge_closes_credentials_without_automatic_refresh() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let auth = r#"Bearer realm="https://rg.fr-par.scw.cloud/token",service="rg.fr-par.scw.cloud""#;
    let fields = [("WWW-Authenticate", auth)];
    let body = br#"{"errors":[{"code":"UNAUTHORIZED","message":"hidden-detail"}]}"#;
    let steps = [Step::new(Method::Get, "/v2/", 401).output(body, &fields)];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
        let token = valid(owner.snapshot(scope, now()));
        let check = || {
            mode.logged_in(
                valid(adapter.client().check()),
                Access::bearer(repo, Operation::Check, &token, &now),
            )
        };
        let failure = invalid(check());
        assert_eq!(
            *failure.error(),
            Error::Rejected {
                code: Some(Code::Unauthorized),
                challenge: Some(Challenge::Bearer)
            }
        );
        assert_eq!(owner.status(), (token.generation(), Rejected));
        assert_eq!(invalid(check()).delivery_phase(), DeliveryPhase::NotSent);
        adapter.complete();
    }
}

#[test]
fn initialized_prefix_and_unused_login_storage_are_cleared() {
    let repo = repository();
    let mut assignment = [0; 512];
    let binding = valid(repo.destination().authentication(&mut assignment));
    let scope = valid(binding.credential_scope());
    let owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
    let token = valid(owner.snapshot(scope, now()));
    for expected in [Operation::Check, Operation::StartUpload] {
        let mut bytes = [0xff; MAX_HEADER_VALUE_BYTES];
        let mut attempt = Access::bearer(repo, expected, &token, &now).attempt(&mut bytes);
        let result = attempt.resolve(repo, Operation::Check, binding.policy());
        if expected == Operation::Check {
            let field = valid(valid(result).ok_or(()));
            assert_eq!(field.as_str(), "Bearer fixture");
        } else {
            assert_eq!(invalid(result), Error::Binding);
        }
        let failure = Failure::not_sent(Error::Limit);
        let _: Failure = invalid(attempt.finish::<(), _>(Err(failure)));
        assert_eq!(bytes, [0; MAX_HEADER_VALUE_BYTES]);
        valid(token.reserve_dispatch(scope, now())).complete();
    }
}

#[test]
fn protected_stream_push_releases_generation_on_success() {
    let repo = repository();
    let mut assignment = [0; 512];
    let scope = valid(valid(repo.destination().authentication(&mut assignment)).credential_scope());
    let owner = valid(Credentials::new(scope, bearer(), lifetime(), now()));
    let token = valid(owner.snapshot(scope, now()));
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    let headers = [
        ("Content-Type", "application/octet-stream"),
        ("Content-Range", "0-1"),
    ];
    let ranges = [("Location", path.as_str()), ("Range", "0-1")];
    let steps = [Step::new(Method::Patch, &path, 202)
        .input(b"ab", &headers)
        .output(&[], &ranges)];
    for mode in MODES {
        let adapter = Fixture::new(&steps);
        let upload = valid(Upload::start(repo, valid(Blob::of(b"abc")), &path, None));
        let mut source = super::stream::Source(Some(b"ab"));
        let limits = valid(StreamLimits::new(8, 8, 8, 32, 1));
        let call = valid(
            adapter
                .client()
                .append_stream(upload, 2, &mut source, limits),
        )
        .confirm_mutation_and_cost(approval());
        let access = Access::bearer(repo, Operation::AppendChunk, &token, &now);
        let mut scratch = [0xff; 8];
        let sent = valid(match mode {
            Mode::Blocking => call.execute_blocking(access, &mut scratch),
            Mode::Send => send(call.execute_async(access, &mut scratch)),
            Mode::Local => ready(call.execute_local_async(access, &mut scratch)),
        });
        assert_eq!(sent.offset(), 2);
        assert_eq!(scratch, [0; 8]);
        valid(token.reserve_dispatch(scope, now())).complete();
        adapter.complete();
    }
}
