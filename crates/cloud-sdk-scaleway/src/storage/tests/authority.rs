use super::*;
use crate::{
    credentials::{AccessKeyPair, CredentialSnapshot, Credentials},
    storage::object::{Object, Upload},
    workflow::Risk,
};
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};

#[test]
fn explicit_policy_rejects_mismatched_effects_and_observations() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let read = || ok(c.get_bucket_policy_status());
    let write = || ok(c.put_object(ok(ObjectKey::new("x")), b"abc", Upload::default()));
    let destroy = || ok(c.delete_bucket());
    assert_eq!(ok(read().risk()), Risk::BillableRead);
    assert_eq!(ok(write().risk()), Risk::BillableMutation);
    assert_eq!(ok(destroy().risk()), Risk::BillableDestructive);
    assert_eq!(Action::GetObject.policy(Intent::Write), Err(Error::Consent));
    assert_eq!(
        Action::DeleteObject.policy(Intent::Read),
        Err(Error::Consent)
    );
    assert_eq!(
        Action::GetBucketPolicyStatus.policy(Intent::Publish),
        Err(Error::Consent)
    );
    assert!(ok(
        Action::PutObjectRetention.requires_observation(Intent::BypassGovernance)
    ));
    assert!(ok(
        Action::DeleteBucketPolicy.requires_observation(Intent::RemoveProtection)
    ));
    assert!(ok(
        Action::PutObjectTagging.requires_observation(Intent::Write)
    ));
    assert!(!ok(Action::PutObject.requires_observation(Intent::Write)));
    assert_eq!(
        destroy()
            .approve(Action::DeleteBucket, Intent::Destroy, budget())
            .err(),
        Some(Error::Consent)
    );
    for remote in [RemoteState::NoChange, RemoteState::Unsatisfied] {
        assert_eq!(
            write()
                .approve_observed(Action::PutObject, Intent::Write, budget(), remote)
                .err(),
            Some(Error::Consent)
        );
    }
    assert!(
        destroy()
            .approve_observed(
                Action::DeleteBucket,
                Intent::Destroy,
                budget(),
                RemoteState::Satisfied
            )
            .is_ok()
    );
}

pub(super) fn pair() -> AccessKeyPair {
    let mut name = *b"TESTACCESS";
    let mut secret = *b"synthetic-only";
    ok(AccessKeyPair::from_mut_bytes(&mut name, &mut secret))
}

fn inspect(
    c: Storage<'_>,
    mock: &Mock<'_>,
    snapshot: &CredentialSnapshot<'_, AccessKeyPair>,
) -> Result<Reply<crate::storage::access::policy::PolicyStatus>> {
    let q = ok(c.get_bucket_policy_status());
    let mut body = vec![1; q.response_capacity()];
    let op = q.approve(Action::GetBucketPolicyStatus, Intent::Read, budget())?;
    op.execute_blocking(
        mock,
        Access::Signed(producer::access(snapshot)),
        Scratch {
            body: &mut body,
            headers: &mut [1; MAX_RESPONSE_HEADER_BYTES],
        },
    )
}

#[test]
fn rotated_or_rejected_generations_never_dispatch_again() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let scope = ok(c.credential_scope());
    let now = CredentialTimestamp::from_seconds(15);
    let mut owner = ok(Credentials::new(scope, pair(), None, now));
    let old = ok(owner.snapshot(scope, now));
    let mock = Mock::new(c, 401, &[], b"");
    ok(owner.rotate(pair(), None, now));
    assert_eq!(inspect(c, &mock, &old).err(), Some(Error::Signing));
    let fresh = ok(owner.snapshot(scope, now));
    assert_eq!(
        inspect(c, &mock, &fresh).err(),
        Some(Error::Service {
            status: 401,
            code: Code::Denied
        })
    );
    assert_eq!(inspect(c, &mock, &fresh).err(), Some(Error::Signing));
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn transport_failure_settles_the_generation_in_all_modes() {
    use cloud_sdk::transport::DeliveryPhase;
    assert_eq!(
        Error::transport(DeliveryPhase::NotSent, Some(StatusCode::OK)),
        Error::DeliveryUnknown
    );
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let observed = |status| {
        TransportFailure::response_started_with_status(ok(StatusCode::new(status).ok_or(())), ())
    };
    for (failure, reusable) in [
        (TransportFailure::not_sent(()), true),
        (observed(200), true),
        (observed(502), true),
        (observed(401), false),
        (observed(403), false),
        (observed(100), false),
        (TransportFailure::response_started(()), false),
        (TransportFailure::possibly_sent(()), false),
    ] {
        for mode in 0..3 {
            let mut mock = Mock::new(c, 200, XML, b"");
            mock.failure = Some(failure);
            let creds = credentials(c);
            let access = Access::Signed(producer::access(&creds));
            let q = ok(c.get_bucket_policy_status());
            let mut body = vec![1; q.response_capacity()];
            let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
            let scratch = Scratch {
                body: &mut body,
                headers: &mut headers,
            };
            let op = ok(q.approve(Action::GetBucketPolicyStatus, Intent::Read, budget()));
            let result = match mode {
                0 => op.execute_blocking(&mock, access, scratch),
                1 => ready(op.execute_async(&mock, access, scratch)),
                _ => ready(op.execute_local_async(&mock, access, scratch)),
            };
            let expected = if failure.phase() == DeliveryPhase::NotSent {
                Error::NotSent
            } else {
                Error::DeliveryUnknown
            };
            assert_eq!(result.err(), Some(expected));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
            assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
            let reserved =
                creds.reserve_dispatch(ok(c.credential_scope()), producer::CLOCK.credential_time());
            assert_eq!(reserved.map(|lease| lease.complete()).is_ok(), reusable);
        }
    }
}

#[test]
fn presigning_cannot_outlive_a_short_generation() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let scope = ok(c.credential_scope());
    let now = CredentialTimestamp::from_seconds(15);
    let validity = ok(CredentialLifetime::from_expires_in(now, 20, 2));
    let owner = ok(Credentials::new(scope, pair(), Some(validity), now));
    let snapshot = ok(owner.snapshot(scope, now));
    let share = |seconds| {
        let q = ok(c.get_object(ok(Object::current("test")), Default::default(), 10));
        let op = ok(q.approve(Action::GetObject, Intent::Read, budget()));
        op.with_presigned(producer::access(&snapshot), seconds, |url, _| {
            url.contains("X-Amz-Expires=")
        })
    };
    assert_eq!(share(21), Err(Error::Signing));
    assert_eq!(share(10), Ok(true));
    ok(owner.revoke());
    assert_eq!(share(10), Err(Error::Signing));
}

#[derive(Default)]
struct MovingClock {
    seconds: AtomicUsize,
    step: usize,
}

impl cloud_sdk::operation::PermitClock for MovingClock {
    fn now(&self) -> PermitTimestamp {
        let n = self.seconds.fetch_add(self.step, Ordering::SeqCst);
        PermitTimestamp::from_seconds(NOW.as_seconds().saturating_add(ok(u64::try_from(n))))
    }
}

impl StorageClock for MovingClock {
    fn credential_time(&self) -> CredentialTimestamp {
        let elapsed = ok(u64::try_from(self.seconds.load(Ordering::SeqCst)));
        CredentialTimestamp::from_seconds(15u64.saturating_add(elapsed))
    }
}

#[test]
fn first_poll_and_last_dispatch_check_the_actual_time() {
    let mut buffer = EndpointStorage::new();
    let c = storage(&mut buffer);
    let mock = Mock::new(c, 200, &[("etag", "ok")], b"");
    let creds = credentials(c);
    let clock = MovingClock::default();
    let access = SigningSnapshot {
        credentials: &creds,
        clock: &clock,
    };
    let op = || {
        ok(
            ok(c.put_object(ok(ObjectKey::new("x")), b"abc", Upload::default())).approve(
                Action::PutObject,
                Intent::Write,
                budget(),
            ),
        )
    };
    let mut body = [1; ERROR_LIMIT];
    let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
    let mut stream = [1; 128];
    let future = op().execute_async(
        &mock,
        Access::Signed(access),
        Scratch {
            body: &mut body,
            headers: &mut headers,
        },
    );
    clock.seconds.store(60, Ordering::SeqCst);
    assert_eq!(ready(future).err(), Some(Error::Consent));
    clock.seconds.store(0, Ordering::SeqCst);
    let produce = op().upload_local_async(
        &mock,
        UploadStream {
            access,
            encoding: UploadEncoding::Identity,
            scratch: &mut stream,
        },
        Scratch {
            body: &mut body,
            headers: &mut headers,
        },
    );
    clock.seconds.store(60, Ordering::SeqCst);
    assert_eq!(ready(produce).err(), Some(Error::Consent));
    // The budget was fresh at issuance but expired during preparation.
    let advance = MovingClock {
        step: 30,
        ..Default::default()
    };
    assert_eq!(
        op().execute_blocking(
            &mock,
            Access::Signed(SigningSnapshot {
                clock: &advance,
                ..access
            }),
            Scratch {
                body: &mut body,
                headers: &mut headers
            }
        )
        .err(),
        Some(Error::Consent)
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
    assert!(body.iter().chain(&headers).chain(&stream).all(|b| *b == 0));
    ok(creds.reserve_dispatch(
        ok(c.credential_scope()),
        CredentialTimestamp::from_seconds(80),
    ))
    .complete();
}
