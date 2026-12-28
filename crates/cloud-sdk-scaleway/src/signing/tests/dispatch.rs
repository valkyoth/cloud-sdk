use super::*;
use crate::credentials::{AccessKeyPair, CredentialScope, Credentials};
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};

fn fixture_keys() -> AccessKeyPair {
    let mut access = *b"PUBLIC-EXAMPLE";
    let mut secret = *b"local-fixture";
    let keys = ok(AccessKeyPair::from_mut_bytes(&mut access, &mut secret));
    assert!(access.iter().chain(&secret).all(|b| *b == 0));
    keys
}

#[test]
fn guarded_signature_is_single_use_and_bounded_by_the_remaining_lifetime() {
    let mut f = fixture(S3, "s3");
    let scope = ok(CredentialScope::new(
        cloud_sdk::service_id!("s3"),
        f.origin,
        ok(ScopeValue::new("fr-par:object")),
    ))
    .with_project(ok(ScopeValue::new("project-id")));
    f.policy = scope.authentication_policy();
    let start = CredentialTimestamp::from_seconds(100);
    let at = CredentialTimestamp::from_seconds(105);
    let validity = Some(ok(CredentialLifetime::from_expires_in(start, 15, 2)));
    let mut owner = ok(Credentials::new(scope, fixture_keys(), validity, start));
    let snapshot = ok(owner.snapshot(scope, at));
    let read = f.prepare(Method::Get, "/test.txt", b"", &[]);
    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    assert!(matches!(
        dispatch.presign(read, at, NOW, 11),
        Err(SigningError::Expiry)
    ));
    assert!(matches!(
        dispatch.sign(read, at, NOW),
        Err(SigningError::Credential)
    ));
    dispatch.complete();

    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    let signed = ok(dispatch.presign(read, at, NOW, 10));
    assert!(
        signed
            .open(
                f.origin,
                UnixTime::from_seconds(NOW.as_seconds().saturating_add(9))
            )
            .is_ok()
    );
    assert!(matches!(
        signed.open(
            f.origin,
            UnixTime::from_seconds(NOW.as_seconds().saturating_add(10))
        ),
        Err(SigningError::Stale)
    ));
    dispatch.complete();

    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    assert!(matches!(
        dispatch.sign(read, at, UnixTime::from_seconds(u64::MAX)),
        Err(SigningError::Expiry)
    ));
    dispatch.complete();

    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    assert!(dispatch.sign(read, at, NOW).is_ok());
    dispatch.complete();
    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    let upload = f.prepare(Method::Put, "/test.txt", b"test", &[]);
    assert!(
        dispatch
            .sign_stream(upload, at, NOW, StreamingVariant::Signed, 8192)
            .is_ok()
    );
    dispatch.complete();
    ok(owner.rotate(fixture_keys(), validity, at));
    assert!(snapshot.reserve_dispatch(scope, at).is_err());
}

#[test]
fn guarded_signature_does_not_take_its_audience_from_the_request() {
    let f = fixture(S3, "s3");
    let scope = ok(CredentialScope::new(
        cloud_sdk::service_id!("s3"),
        f.origin,
        ok(ScopeValue::new("other")),
    ));
    let at = CredentialTimestamp::from_seconds(100);
    let owner = ok(Credentials::new(scope, fixture_keys(), None, at));
    let snapshot = ok(owner.snapshot(scope, at));
    let mut dispatch = ok(snapshot.reserve_dispatch(scope, at));
    let read = f.prepare(Method::Get, "/test.txt", b"", &[]);
    assert!(matches!(
        dispatch.sign(read, at, NOW),
        Err(SigningError::Scope)
    ));
    dispatch.complete();
}
