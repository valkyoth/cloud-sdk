use super::*;
use m::*;
use secret::{Change, Creation, Expiration, Expiry, Kind, Owner, Snapshot};

pub(super) const BASE: &str = "/secret-manager/v1beta1/regions/fr-par";
pub(super) fn base() -> String {
    format!("{BASE}/secrets/{SECRET}")
}

pub(super) fn current() -> Snapshot<'static> {
    Snapshot {
        id: rid(SECRET),
        ready: true,
        managed: false,
        versions: 2,
        edge: false,
        vpn: false,
        deletion: None,
        settings: Creation {
            name: "sales",
            path: "/app",
            kind: Kind::Opaque,
            protected: false,
            key: Some(rid(KEY)),
            policy: None,
        },
    }
}

fn reply() -> String {
    format!(
        r#"{{"id":"{SECRET}","srn":"srn://secret-manager.scw.eu/regions/fr-par/secrets/{SECRET}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"sales","status":"ready","version_count":2,"managed":false,"protected":false,"type":"opaque","path":"/app","key_id":"{KEY}","region":"fr-par"}}"#
    )
}
fn with(extra: &str) -> String {
    reply().replace(r#""name":"sales""#, &format!(r#""name":"sales",{extra}"#))
}

#[test]
fn secret_metadata_and_filter_provenance() -> Result<()> {
    let get = GetSecret::request(SECRET)?;
    for bad in [
        reply().replace(SECRET, OTHER),
        reply().replace(ORG, OTHER),
        reply().replace(PROJECT, OTHER),
        reply().replace("fr-par", "nl-ams"),
        reply().replace(&format!("/secrets/{SECRET}"), &format!("/secrets/{OTHER}")),
    ] {
        invalid(read(), &get, &bad, ContractError::Scope);
    }
    for bad in [
        with(r#""data":"QQ==""#),
        reply().replace("opaque", "unknown_type"),
        reply().replace("ready", "invalid"),
        with(r#""used_by":["other"]"#),
    ] {
        invalid(read(), &get, &bad, ContractError::Value);
    }
    let _ = read().exchange(get, Method::Get, &base(), None, &reply());
    let list = ListSecrets::request(false)?
        .with(ListSecrets::PROJECT_ID, PROJECT)?
        .with(ListSecrets::PAGE_SIZE, 2)?
        .with(ListSecrets::PATH, "/app")?
        .with(ListSecrets::TYPE_, "opaque")?
        .with(ListSecrets::EPHEMERAL, false)?;
    invalid(
        read(),
        &list,
        &page("secrets", &reply().replace("/app", "/etc")),
        ContractError::Scope,
    );
    invalid(
        read(),
        &list,
        &page(
            "secrets",
            &with(r#""deletion_requested_at":"2025-01-01T00:00:00Z""#),
        ),
        ContractError::Scope,
    );
    let response=read().exchange(list,Method::Get,&format!("{BASE}/secrets?project_id={PROJECT}&page_size=2&path=%2Fapp&ephemeral=false&type=opaque&scheduled_for_deletion=false"),None,&page("secrets",&reply()));
    assert_eq!(response.page().and_then(Page::total), Some(1));
    read().rejects(&ListSecrets::request(false)?, ContractError::Missing);
    read().rejects(
        &ListSecrets::request(true)?
            .with(ListSecrets::PROJECT_ID, PROJECT)?
            .with(ListSecrets::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    Ok(())
}

#[test]
fn experimental_catalog_and_scoped_browse() -> Result<()> {
    let cx = Case {
        intent: read().intent.experimental(),
        ..read()
    };
    let types = ListSecretTypes::request(PROJECT)?.with(ListSecretTypes::PAGE, 1)?;
    read().rejects(&types, ContractError::Intent);
    invalid(
        cx,
        &types,
        &page("types", r#""unknown_type""#),
        ContractError::Value,
    );
    let _ = cx.exchange(
        types,
        Method::Get,
        &format!("{BASE}/secret-types?project_id={PROJECT}&page=1"),
        None,
        &page("types", r#""ssh_key""#),
    );
    let tags = ListTags::request(PROJECT)?.with(ListTags::PAGE_SIZE, 3)?;
    invalid(
        cx,
        &tags,
        &page("tags", r#""tag","tag""#),
        ContractError::Duplicate,
    );
    let _ = cx.exchange(
        tags,
        Method::Get,
        &format!("{BASE}/tags?project_id={PROJECT}&page_size=3"),
        None,
        &page("tags", r#""tag""#),
    );
    let browse = BrowseSecrets::request("/app/")?
        .with(BrowseSecrets::PROJECT_ID, PROJECT)?
        .with(BrowseSecrets::PAGE_SIZE, 5)?;
    let result = format!(
        r#"{{"current_path":"/app","items":[{{"name":"a","folder":{{}}}},{{"name":"b","secret":{{"id":"{SECRET}","version_count":2,"protected":true,"type":"opaque"}}}}],"total_count":2}}"#
    );
    invalid(
        cx,
        &browse,
        &result.replace("/app", "/wrong"),
        ContractError::Scope,
    );
    cx.rejects(&BrowseSecrets::request("/")?, ContractError::Missing);
    let out = cx.exchange(
        browse,
        Method::Get,
        &format!("{BASE}/secrets/browse?project_id={PROJECT}&prefix=%2Fapp%2F&page_size=5"),
        None,
        &result,
    );
    assert_eq!(out.page().and_then(Page::total), Some(2));
    Ok(())
}

#[test]
fn customer_key_and_ephemeral_policy() -> Result<()> {
    let c = Creation {
        policy: Some(Expiry {
            time: Some(Duration::new(3600, 0)?),
            once: true,
            action: Expiration::Disable,
        }),
        ..current().settings
    };
    let approval = Action::CreateSecret(c);
    let policy = EphemeralPolicyInput::object()?
        .with(EphemeralPolicyInput::TIME_TO_LIVE, "3600s")?
        .with(EphemeralPolicyInput::EXPIRES_ONCE_ACCESSED, true)?
        .with(EphemeralPolicyInput::ACTION, "disable")?;
    let request = CreateSecret::request(PROJECT, "sales", "opaque", "/app", false)?
        .with(CreateSecret::KEY_ID, KEY)?
        .with(CreateSecret::EPHEMERAL_POLICY, &policy)?;
    let raw = r#""ephemeral_policy":{"time_to_live":"3600s","expires_once_accessed":true,"action":"disable"}"#;
    let expected = format!(
        r#"{{"project_id":"{PROJECT}","name":"sales","type":"opaque","path":"/app",{raw},"protected":false,"key_id":"{KEY}"}}"#
    );
    let result = with(raw).replace("count\":2", "count\":0");
    for wrong in [
        Creation { key: None, ..c },
        Creation {
            kind: Kind::Basic,
            ..c
        },
        Creation { policy: None, ..c },
        Creation {
            protected: true,
            ..c
        },
    ] {
        review(&Action::CreateSecret(wrong)).rejects(&request, ContractError::Intent);
    }
    for bad in [
        result.replace(KEY, OTHER),
        result.replace("disable", "delete"),
        result.replace("3600s", "3601s"),
    ] {
        invalid(review(&approval), &request, &bad, ContractError::Scope);
    }
    let _ = review(&approval).exchange(
        request,
        Method::Post,
        &format!("{BASE}/secrets"),
        Some(&expected),
        &result,
    );
    let update = Action::Secret(current(), Change::Update(None));
    let request = UpdateSecret::request(SECRET)?
        .with(UpdateSecret::NAME, "updated")?
        .with(UpdateSecret::TAGS, &["one"])?;
    invalid(
        review(&update),
        &request,
        &with(r#""tags":["one"]"#),
        ContractError::Scope,
    );
    let _ = review(&update).exchange(
        request,
        Method::Patch,
        &base(),
        Some(r#"{"name":"updated","tags":["one"]}"#),
        &with(r#""tags":["one"]"#).replace("sales", "updated"),
    );
    for path in ["", "not/absolute", "/app//x", "/app/../x", "/%2e%2e"] {
        review(&update).rejects(
            &UpdateSecret::request(SECRET)?.with(UpdateSecret::PATH, path)?,
            ContractError::Value,
        );
    }
    for ttl in ["0s", "-10s", "31536001s"] {
        let policy = EphemeralPolicyInput::object()?
            .with(EphemeralPolicyInput::TIME_TO_LIVE, ttl)?
            .with(EphemeralPolicyInput::EXPIRES_ONCE_ACCESSED, false)?
            .with(EphemeralPolicyInput::ACTION, "delete")?;
        review(&update).rejects(
            &UpdateSecret::request(SECRET)?.with(UpdateSecret::EPHEMERAL_POLICY, &policy)?,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn ownership_and_protection_require_distinct_actions() -> Result<()> {
    let old = current();
    let protected = Snapshot {
        settings: Creation {
            protected: true,
            ..old.settings
        },
        ..old
    };
    let add = AddSecretOwner::request(SECRET, "edge_services")?;
    review(&Action::Secret(old, Change::AddOwner(Owner::Vpn))).rejects(&add, ContractError::Intent);
    let _ = review(&Action::Secret(old, Change::AddOwner(Owner::Edge))).exchange(
        add,
        Method::Post,
        &format!("{}/add-owner", base()),
        Some(r#"{"product":"edge_services"}"#),
        "",
    );
    let _ = review(&Action::Secret(old, Change::Protect)).exchange(
        ProtectSecret::request(SECRET)?,
        Method::Post,
        &format!("{}/protect", base()),
        Some("{}"),
        &reply().replace("protected\":false", "protected\":true"),
    );
    let _ = review(&Action::Secret(protected, Change::Unprotect)).exchange(
        UnprotectSecret::request(SECRET)?,
        Method::Post,
        &format!("{}/unprotect", base()),
        Some("{}"),
        &reply(),
    );
    let scheduled = Snapshot {
        deletion: Some(at(1_749_999_900)),
        ..old
    };
    let restore = RestoreSecret::request(SECRET)?;
    review(&Action::Secret(
        scheduled,
        Change::RestoreBefore(at(1_750_000_000)),
    ))
    .rejects(&restore, ContractError::Intent);
    let _ = review(&Action::Secret(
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
    let delete = DeleteSecret::request(SECRET)?;
    for wrong in [
        protected,
        scheduled,
        Snapshot {
            ready: false,
            ..old
        },
        Snapshot {
            managed: true,
            ..old
        },
        Snapshot { vpn: true, ..old },
    ] {
        review(&Action::Secret(wrong, Change::DeletePermanently))
            .rejects(&delete, ContractError::Intent);
    }
    let _ = review(&Action::Secret(old, Change::DeletePermanently)).exchange(
        delete,
        Method::Delete,
        &base(),
        None,
        "",
    );
    Ok(())
}
