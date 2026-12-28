use super::*;
use crate::{storage::bucket::Versioning, wire::scalar::Timestamp};

#[test]
fn object_lock_is_irreversible_and_requires_versioning() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let rule = |period| Lock {
        default: Some(DefaultRetention {
            mode: Mode::Compliance,
            period,
        }),
    };
    let lock = rule(Period::Years(1));
    assert_eq!(
        c.put_object_lock_configuration(Versioning::Suspended, lock)
            .err(),
        Some(Error::Consent)
    );
    assert_eq!(
        c.with_object_lock()
            .put_bucket_versioning(Versioning::Suspended)
            .err(),
        Some(Error::Consent)
    );
    for period in [Period::Days(0), Period::Years(u32::MAX)] {
        assert!(
            c.put_object_lock_configuration(Versioning::Enabled, rule(period))
                .is_err()
        );
    }
    let put = || c.put_object_lock_configuration(Versioning::Enabled, lock);
    let doc = ok(put());
    assert_eq!(
        ok(put())
            .approve(
                Action::PutObjectLockConfiguration,
                Intent::Security,
                budget()
            )
            .err(),
        Some(Error::Consent)
    );
    ok(exchange(
        put,
        Action::PutObjectLockConfiguration,
        Intent::Irreversible,
        200,
        &[],
        b"",
    ));
    let read = |body: &[u8]| {
        exchange(
            || c.get_object_lock_configuration(),
            Action::GetObjectLockConfiguration,
            Intent::Read,
            200,
            XML,
            body,
        )
    };
    assert_eq!(ok(read(doc.body())).value, lock);
    let raw = ok(core::str::from_utf8(doc.body()));
    for invalid in [
        raw.replace("Enabled</", "Disabled</"),
        raw.replace("</Years>", "</Years><Days>1</Days>"),
        raw.replace("COMPLIANCE", "OTHER"),
    ] {
        assert!(read(invalid.as_bytes()).is_err());
    }
}

#[test]
fn legal_hold_on_exact_version() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    assert!(
        c.put_object_legal_hold(ok(Object::current("record")), Hold::On)
            .is_err()
    );
    for (hold, intent) in [
        (Hold::On, Intent::Security),
        (Hold::Off, Intent::RemoveProtection),
    ] {
        let put = || c.put_object_legal_hold(version(), hold);
        ok(exchange(
            put,
            Action::PutObjectLegalHold,
            intent,
            200,
            &[],
            b"",
        ));
        let doc = ok(put());
        assert_eq!(doc.target(), "/record?legal-hold&versionId=v%2B1");
        assert_eq!(
            ok(exchange(
                || c.get_object_legal_hold(version()),
                Action::GetObjectLegalHold,
                Intent::Read,
                200,
                XML,
                doc.body()
            ))
            .value,
            hold
        );
    }
}

#[test]
fn retention_guards_bypass_and_expiry() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let rule = |mode, date| Retention {
        mode,
        until: ok(Timestamp::parse(date)),
    };
    let early = rule(Mode::Governance, "2029-01-01T00:00:00Z");
    let late = rule(Mode::Governance, "2030-01-01T00:00:00Z");
    let protected = Retention {
        mode: Mode::Compliance,
        ..late
    };
    let update = |current, desired, bypass_governance| RetentionUpdate {
        current,
        desired,
        bypass_governance,
    };
    let run = |u| c.put_object_retention(version(), u);
    let bypass = update(Some(late), early, true);
    assert!(
        c.put_object_retention(ok(Object::current("record")), bypass)
            .is_err()
    );
    for u in [
        update(Some(protected), early, true),
        update(Some(protected), late, false),
        update(Some(late), early, false),
        update(Some(early), late, true),
        update(None, early, true),
        update(
            Some(late),
            Retention {
                mode: Mode::Compliance,
                ..early
            },
            true,
        ),
    ] {
        assert_eq!(run(u).err(), Some(Error::Consent));
    }
    let action = Action::PutObjectRetention;
    let past = rule(Mode::Governance, "2023-11-14T22:13:59Z");
    assert_eq!(
        ok(run(update(None, past, false)))
            .approve(action, Intent::Security, budget())
            .err(),
        Some(Error::Consent)
    );
    assert_eq!(
        ok(run(bypass))
            .approve(action, Intent::Security, budget())
            .err(),
        Some(Error::Consent)
    );
    assert_eq!(
        ok(run(bypass)).header("x-amz-bypass-governance-retention"),
        Some("true")
    );
    ok(exchange(
        || run(bypass),
        action,
        Intent::BypassGovernance,
        200,
        &[],
        b"",
    ));
    let put = || run(update(Some(early), protected, false));
    ok(exchange(put, action, Intent::Irreversible, 200, &[], b""));
    let doc = ok(put());
    assert_eq!(doc.header("x-amz-bypass-governance-retention"), None);
    let get = || c.get_object_retention(version());
    assert_eq!(
        ok(exchange(
            get,
            Action::GetObjectRetention,
            Intent::Read,
            200,
            XML,
            doc.body()
        ))
        .value,
        protected
    );
}

pub(super) fn exercise() {
    object_lock_is_irreversible_and_requires_versioning();
    legal_hold_on_exact_version();
    retention_guards_bypass_and_expiry();
}
