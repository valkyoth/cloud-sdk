use super::*;
use k::*;
use key::{Algorithm, Change, Creation, Level, Origin, Rotation, Snapshot, State};

mod imports;

const BASE: &str = "/key-manager/v1alpha1/regions/fr-par";
fn base() -> String {
    format!("{BASE}/keys/{KEY}")
}

pub(super) fn current() -> Snapshot<'static> {
    Snapshot {
        id: rid(KEY),
        algorithm: Algorithm::Aes256Gcm,
        origin: Origin::Managed,
        level: Level::Software,
        state: State::Enabled,
        rotations: 2,
        protected: false,
        locked: false,
        rotation: None,
    }
}
fn reply() -> String {
    format!(
        r#"{{"id":"{KEY}","srn":"srn://key-manager.scw.eu/regions/fr-par/keys/{KEY}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"sales","usage":{{"symmetric_encryption":"aes_256_gcm"}},"state":"enabled","rotation_count":2,"protected":false,"locked":false,"origin":"scaleway_kms","protection_level":"software","region":"fr-par"}}"#
    )
}
fn with(extra: &str) -> String {
    reply().replace(r#""name":"sales""#, &format!(r#""name":"sales",{extra}"#))
}

#[test]
fn catalog_and_key_pages_cannot_widen_scope() -> Result<()> {
    let cx = Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..read()
    };
    let query = ListAlgorithms::request()?.with(
        ListAlgorithms::USAGES,
        &["symmetric_encryption", "asymmetric_signing"],
    )?;
    let result = r#"{"algorithms":[{"usage":"symmetric_encryption","name":"aes_256_gcm","recommended":true}]}"#;
    invalid(
        cx,
        &query,
        &result.replace("symmetric_encryption", "asymmetric_signing"),
        ContractError::Scope,
    );
    invalid(
        cx,
        &query,
        &result.replace("aes_256_gcm", "other"),
        ContractError::Value,
    );
    let response = cx.exchange(
        query,
        Method::Get,
        &format!("{BASE}/algorithms?usages=symmetric_encryption&usages=asymmetric_signing"),
        None,
        result,
    );
    assert!(response.page().is_none());
    let keys = ListKeys::request(false)?
        .with(ListKeys::PROJECT_ID, PROJECT)?
        .with(ListKeys::PAGE, 1)?
        .with(ListKeys::PAGE_SIZE, 2)?
        .with(ListKeys::TAGS, &["daily"])?
        .with(ListKeys::USAGE, "symmetric_encryption")?
        .with(ListKeys::PROTECTION_LEVEL, "software")?;
    let item = with(r#""tags":["daily"]"#);
    invalid(
        read(),
        &keys,
        &page("keys", &item.replace(PROJECT, OTHER)),
        ContractError::Scope,
    );
    invalid(
        read(),
        &keys,
        &page("keys", &item.replace("daily", "unexpected")),
        ContractError::Scope,
    );
    invalid(
        read(),
        &keys,
        &page("keys", &format!("{item},{item}")),
        ContractError::Duplicate,
    );
    let out=read().exchange(keys,Method::Get,&format!("{BASE}/keys?project_id={PROJECT}&page=1&page_size=2&tags=daily&usage=symmetric_encryption&scheduled_for_deletion=false&protection_level=software"),None,&page("keys",&item));
    assert_eq!(out.page().and_then(Page::total), Some(1));
    read().rejects(&ListKeys::request(false)?, ContractError::Missing);
    read().rejects(
        &ListKeys::request(false)?.with(ListKeys::PROJECT_ID, OTHER)?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn metadata_and_rotation_history() -> Result<()> {
    let get = GetKey::request(KEY)?;
    for wrong in [
        reply().replace(KEY, OTHER),
        reply().replace(ORG, OTHER),
        reply().replace("fr-par", "pl-waw"),
        reply().replace(&format!("/keys/{KEY}"), &format!("/keys/{OTHER}")),
    ] {
        invalid(read(), &get, &wrong, ContractError::Scope);
    }
    for wrong in [
        reply().replace("enabled", "unknown_state"),
        with(r#""key_material":"AA==""#),
        with(r#""deletion_requested_at":"2025-01-02T00:00:00Z""#),
    ] {
        invalid(read(), &get, &wrong, ContractError::Value);
    }
    let _ = read().exchange(get, Method::Get, &base(), None, &reply());
    let list = ListKeyRotations::request(KEY)?
        .with(ListKeyRotations::PAGE_SIZE, 2)?
        .with(ListKeyRotations::STATUS, &["enabled", "deleted"])?;
    let item = format!(
        r#"{{"key_id":"{KEY}","index":1,"status":"deleted","manually_rotated":false,"deleted_at":"2025-01-01T00:00:00Z"}}"#
    );
    invalid(
        read(),
        &list,
        &page("rotations", &item.replace(KEY, OTHER)),
        ContractError::Scope,
    );
    invalid(
        read(),
        &list,
        &page("rotations", &item.replace(r#""deleted""#, r#""enabled""#)),
        ContractError::Value,
    );
    let out = read().exchange(
        list,
        Method::Get,
        &format!(
            "{}/rotations?page_size=2&status=enabled&status=deleted",
            base()
        ),
        None,
        &page("rotations", &item),
    );
    assert_eq!(out.page().map(Page::count), Some(1));
    Ok(())
}

#[test]
fn provision_schedule_and_update() -> Result<()> {
    let choice = Creation {
        algorithm: Algorithm::Aes256Gcm,
        origin: Origin::Managed,
        level: Level::Software,
        protected: false,
        rotation: Some(Rotation {
            period: Duration::new(86400, 0)?,
            next: None,
        }),
    };
    let usage =
        KeyUsageInput::object()?.with(KeyUsageInput::SYMMETRIC_ENCRYPTION, "aes_256_gcm")?;
    let schedule = KeyRotationPolicyInput::object()?
        .with(KeyRotationPolicyInput::ROTATION_PERIOD, "86400s")?;
    let create = CreateKey::request(PROJECT, &usage, true, "scaleway_kms", "software")?
        .with(CreateKey::NAME, "sales")?
        .with(CreateKey::ROTATION_POLICY, &schedule)?;
    let approved = Action::CreateKey(choice);
    read().rejects(&create, ContractError::Intent);
    review(&Action::CreateKey(Creation {
        level: Level::Hsm,
        ..choice
    }))
    .rejects(&create, ContractError::Intent);
    review(&Action::CreateKey(Creation {
        algorithm: Algorithm::Oaep2048,
        ..choice
    }))
    .rejects(&create, ContractError::Intent);
    let response=with(r#""rotation_policy":{"rotation_period":"86400s","next_rotation_at":"2026-01-01T00:00:00Z"}"#).replace("count\":2","count\":0");
    invalid(
        review(&approved),
        &create,
        &response.replace("86400s", "86401s"),
        ContractError::Scope,
    );
    let body = format!(
        r#"{{"project_id":"{PROJECT}","name":"sales","usage":{{"symmetric_encryption":"aes_256_gcm"}},"rotation_policy":{{"rotation_period":"86400s"}},"unprotected":true,"origin":"scaleway_kms","protection_level":"software"}}"#
    );
    let _ = review(&approved).exchange(
        create,
        Method::Post,
        &format!("{BASE}/keys"),
        Some(&body),
        &response,
    );
    let action = Action::Key(current(), Change::Update(None));
    let update = UpdateKey::request(KEY)?
        .with(UpdateKey::DESCRIPTION, "new")?
        .with(UpdateKey::TAGS, &["one"])?;
    invalid(
        review(&action),
        &update,
        &with(r#""description":"other","tags":["one"]"#),
        ContractError::Scope,
    );
    let _ = review(&action).exchange(
        update,
        Method::Patch,
        &base(),
        Some(r#"{"description":"new","tags":["one"]}"#),
        &with(r#""description":"new","tags":["one"]"#),
    );
    for bad in ["86399s", "31536001s", "-1s", ""] {
        let policy =
            KeyRotationPolicyInput::object()?.with(KeyRotationPolicyInput::ROTATION_PERIOD, bad)?;
        review(&action).rejects(
            &UpdateKey::request(KEY)?.with(UpdateKey::ROTATION_POLICY, &policy)?,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn lifecycle_and_deletion() -> Result<()> {
    let key = current();
    let protected = Snapshot {
        protected: true,
        ..key
    };
    let enable = Snapshot {
        state: State::Disabled,
        ..key
    };
    let scheduled = Snapshot {
        state: State::Scheduled(at(1_749_999_998)),
        ..key
    };
    let protected_reply = reply().replace("protected\":false", "protected\":true");
    let _ = review(&Action::Key(key, Change::Protect)).exchange(
        ProtectKey::request(KEY)?,
        Method::Post,
        &format!("{}/protect", base()),
        Some("{}"),
        &protected_reply,
    );
    let _ = review(&Action::Key(protected, Change::Unprotect)).exchange(
        UnprotectKey::request(KEY)?,
        Method::Post,
        &format!("{}/unprotect", base()),
        Some("{}"),
        &reply(),
    );
    let _ = review(&Action::Key(key, Change::Disable)).exchange(
        DisableKey::request(KEY)?,
        Method::Post,
        &format!("{}/disable", base()),
        Some("{}"),
        &reply().replace("enabled", "disabled"),
    );
    let _ = review(&Action::Key(enable, Change::Enable)).exchange(
        EnableKey::request(KEY)?,
        Method::Post,
        &format!("{}/enable", base()),
        Some("{}"),
        &reply(),
    );
    let rotation = Action::Key(key, Change::Rotate);
    let rotate = RotateKey::request(KEY)?;
    for count in [1, 2, 4] {
        invalid(
            review(&rotation),
            &rotate,
            &reply().replace("count\":2", &format!("count\":{count}")),
            ContractError::Scope,
        );
    }
    let _ = review(&rotation).exchange(
        rotate,
        Method::Post,
        &format!("{}/rotate", base()),
        Some("{}"),
        &reply().replace("count\":2", "count\":3"),
    );
    let restore = RestoreKey::request(KEY)?;
    review(&Action::Key(
        scheduled,
        Change::RestoreBefore(at(1_750_000_000)),
    ))
    .rejects(&restore, ContractError::Intent);
    let _ = review(&Action::Key(
        scheduled,
        Change::RestoreBefore(at(1_750_000_100)),
    ))
    .exchange(
        restore,
        Method::Post,
        &format!("{}/restore", base()),
        Some("{}"),
        &reply(),
    );
    let delete = DeleteKey::request(KEY)?;
    for bad in [
        scheduled,
        protected,
        Snapshot {
            locked: true,
            ..key
        },
        Snapshot {
            id: rid(OTHER),
            ..key
        },
    ] {
        review(&Action::Key(bad, Change::DeletePermanently))
            .rejects(&delete, ContractError::Intent);
    }
    let _ = review(&Action::Key(key, Change::DeletePermanently)).exchange(
        delete,
        Method::Delete,
        &base(),
        None,
        "",
    );
    Ok(())
}
