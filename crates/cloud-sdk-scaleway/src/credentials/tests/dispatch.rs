use super::*;
use cloud_sdk::authentication::{CredentialAttemptStatus, CredentialLifetime};

const REJECTED: CredentialError =
    CredentialError::Attempt(CredentialAttemptError::GenerationRejected);
const STALE: CredentialError = CredentialError::Attempt(CredentialAttemptError::StaleGeneration);
const BUSY: CredentialError = CredentialError::Attempt(CredentialAttemptError::DispatchBusy);

fn lifetime(start: u64) -> CredentialLifetime {
    CredentialLifetime::from_expires_in(time(start), 60, 10)
        .unwrap_or_else(|_| unreachable!("invalid fixture lifetime"))
}

#[test]
fn admission_is_exclusive_and_material_can_only_be_prepared_once() -> Result<(), CredentialError> {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<Credentials<'_, XAuthToken>>();
    send_sync::<CredentialSnapshot<'_, XAuthToken>>();
    send_sync::<CredentialDispatch<'_, XAuthToken>>();
    let mut owner = Credentials::new(scope(), token(), None, time(0))?;
    let first = owner.snapshot(scope(), time(0))?;
    let other = owner.snapshot(scope(), time(0))?;
    let mut active = first.reserve_dispatch(scope(), time(0))?;
    assert_eq!(other.reserve_dispatch(scope(), time(0)).err(), Some(BUSY));
    assert_eq!(owner.rotate(token(), None, time(0)), Err(BUSY));
    assert_eq!(owner.revoke(), Err(BUSY));
    assert_eq!(other.revoke(), Err(BUSY));
    active.with_material(time(0), |token| {
        token.with_token(|bytes| assert_eq!(bytes, b"local-fixture"));
    })?;
    assert_eq!(
        active.with_material(time(0), |_| ()),
        Err(CredentialError::AlreadyPrepared)
    );
    let debug = format!("{owner:?} {first:?} {active:?}");
    assert!(!debug.contains("fixture"));
    assert!(!debug.contains("scaleway.com"));
    assert_eq!(debug.matches("[redacted]").count(), 3);
    active.complete();
    other.reserve_dispatch(scope(), time(0))?.reject()?;
    assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
    assert_eq!(
        first.reserve_dispatch(scope(), time(0)).err(),
        Some(REJECTED)
    );
    Ok(())
}

#[test]
fn clone_revocation_is_global_but_does_not_follow_rotation() -> Result<(), CredentialError> {
    let mut owner = Credentials::new(scope(), token(), None, time(0))?;
    let independent = Credentials::new(scope(), token(), None, time(0))?;
    let old = owner.snapshot(scope(), time(0))?;
    let cloned = old.clone();
    assert_eq!(old.generation(), cloned.generation());
    cloned.revoke()?;
    old.revoke()?;
    assert_eq!(owner.snapshot(scope(), time(0)).err(), Some(REJECTED));
    assert_eq!(old.reserve_dispatch(scope(), time(0)).err(), Some(REJECTED));
    assert!(independent.snapshot(scope(), time(0)).is_ok());
    let mut source = *b"new-fixture";
    let next = owner.rotate(XAuthToken::from_mut_bytes(&mut source)?, None, time(0))?;
    assert_eq!(next.get(), 2);
    assert!(source.iter().all(|b| *b == 0));
    assert_eq!(old.revoke(), Err(STALE));
    assert_eq!(cloned.reserve_dispatch(scope(), time(0)).err(), Some(STALE));
    let current = owner.snapshot(scope(), time(0))?;
    let mut dispatch = current.reserve_dispatch(scope(), time(0))?;
    dispatch.with_material(time(0), |token| {
        token.with_token(|bytes| assert_eq!(bytes, b"new-fixture"));
    })?;
    dispatch.complete();
    Ok(())
}

#[test]
fn cancelled_dispatch_fails_closed_even_after_preparation() -> Result<(), CredentialError> {
    let mut owner = Credentials::new(scope(), token(), None, time(0))?;
    for prepared in [false, true] {
        let snapshot = owner.snapshot(scope(), time(0))?;
        let mut dispatch = snapshot.reserve_dispatch(scope(), time(0))?;
        if prepared {
            dispatch.with_material(time(0), |_| ())?;
        }
        drop(dispatch);
        assert_eq!(owner.snapshot(scope(), time(0)).err(), Some(REJECTED));
        owner.rotate(token(), None, time(0))?;
    }
    Ok(())
}

#[test]
fn queued_attempts_recheck_expiry_and_never_resurrect() -> Result<(), CredentialError> {
    let schedule = Some(lifetime(100));
    for (now, error) in [
        (99, CredentialError::ClockRollback),
        (160, CredentialError::Expired),
        (u64::MAX, CredentialError::Expired),
    ] {
        assert_eq!(
            Credentials::new(scope(), token(), schedule, time(now)).err(),
            Some(error)
        );
    }
    let owner = Credentials::new(scope(), token(), schedule, time(100))?;
    let queued = owner.snapshot(scope(), time(149))?;
    assert_eq!(
        owner.snapshot(scope(), time(148)).err(),
        Some(CredentialError::ClockRollback)
    );
    let other = owner.snapshot(scope(), time(150))?;
    let mut dispatch = queued.reserve_dispatch(scope(), time(159))?;
    let mut prepared = false;
    assert_eq!(
        dispatch.with_material(time(160), |_| prepared = true),
        Err(CredentialError::Expired)
    );
    assert!(!prepared);
    dispatch.complete();
    assert_eq!(
        other.reserve_dispatch(scope(), time(159)).err(),
        Some(CredentialError::ClockRollback)
    );
    assert_eq!(
        queued.reserve_dispatch(scope(), time(160)).err(),
        Some(CredentialError::Expired)
    );
    assert_eq!(
        owner.snapshot(scope(), time(u64::MAX)).err(),
        Some(CredentialError::Expired)
    );
    Ok(())
}

#[test]
fn foreign_stale_and_rejected_updates_cannot_overwrite_the_owner() -> Result<(), CredentialError> {
    let mut owner = Credentials::new(scope(), token(), None, time(0))?;
    let other = Credentials::new(scope(), token(), None, time(0))?;
    let foreign = other.snapshot(scope(), time(0))?;
    let pending = owner.snapshot(scope(), time(0))?;
    assert_eq!(foreign.generation(), pending.generation());
    assert_eq!(
        owner.rotate_if_current(&foreign, token(), None, time(0)),
        Err(CredentialError::Attempt(
            CredentialAttemptError::ForeignState
        ))
    );
    let next = owner.rotate_if_current(&pending, token(), None, time(0))?;
    assert_eq!(
        owner.rotate_if_current(&pending, token(), None, time(0)),
        Err(STALE)
    );
    assert_eq!(pending.revoke(), Err(STALE));
    let current = owner.snapshot(scope(), time(0))?;
    owner.revoke()?;
    assert_eq!(
        owner.rotate_if_current(&current, token(), None, time(0)),
        Err(REJECTED)
    );
    assert_eq!(owner.status(), (next, CredentialAttemptStatus::Rejected));
    Ok(())
}

#[test]
fn failed_rotation_preserves_material_and_lifetime_mode() -> Result<(), CredentialError> {
    let original = Some(lifetime(100));
    let mut owner = Credentials::new(scope(), token(), original, time(100))?;
    let initial = owner.snapshot(scope(), time(130))?;
    let status = owner.status();
    for (replacement, now, error) in [
        (None, 130, CredentialError::LifetimeModeChanged),
        (Some(lifetime(105)), 129, CredentialError::ClockRollback),
        (Some(lifetime(135)), 130, CredentialError::ClockRollback),
        (Some(lifetime(70)), 130, CredentialError::Expired),
    ] {
        assert_eq!(owner.rotate(token(), replacement, time(now)), Err(error));
        assert_eq!(owner.status(), status);
        assert_eq!(owner.lifetime(), original);
    }
    initial.reserve_dispatch(scope(), time(159))?.complete();
    assert_eq!(
        owner.snapshot(scope(), time(160)).err(),
        Some(CredentialError::Expired)
    );
    let renewed = Some(lifetime(160));
    assert_eq!(
        owner.rotate_if_current(&initial, token(), renewed, time(160)),
        Err(CredentialError::Expired)
    );
    owner.rotate(token(), renewed, time(160))?;
    assert_eq!(owner.lifetime(), renewed);
    assert_eq!(owner.scope(), scope());
    assert!(owner.snapshot(scope(), time(160)).is_ok());
    let mut static_owner = Credentials::new(scope(), token(), None, time(0))?;
    assert_eq!(
        static_owner.rotate(token(), original, time(100)),
        Err(CredentialError::LifetimeModeChanged)
    );
    assert!(static_owner.snapshot(scope(), time(u64::MAX)).is_ok());
    Ok(())
}

#[test]
fn key_pair_rotation_never_combines_generations() -> Result<(), CredentialError> {
    let mut access = *b"old-id";
    let mut secret = *b"old-field";
    let first = AccessKeyPair::from_mut_bytes(&mut access, &mut secret)?;
    let mut owner = Credentials::new(scope(), first, None, time(0))?;
    let old = owner.snapshot(scope(), time(0))?;
    let mut access = *b"new-id";
    let mut secret = *b"new-field";
    owner.rotate(
        AccessKeyPair::from_mut_bytes(&mut access, &mut secret)?,
        None,
        time(0),
    )?;
    assert_eq!(old.reserve_dispatch(scope(), time(0)).err(), Some(STALE));
    let next = owner.snapshot(scope(), time(0))?;
    let mut dispatch = next.reserve_dispatch(scope(), time(0))?;
    dispatch.with_material(time(0), |pair| {
        pair.with_keys(|id, key| assert!(id == b"new-id" && key == b"new-field"));
    })?;
    dispatch.complete();
    Ok(())
}
