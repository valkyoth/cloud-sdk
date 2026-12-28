use super::*;
use m::*;
use secret::{Expiration, Expiry, Selector, Status, Version, VersionChange};

fn base() -> String {
    format!("{}/versions", secrets::base())
}
pub(super) fn latest() -> Version {
    Version {
        revision: 2,
        status: Status::Enabled,
        latest: true,
        properties: None,
    }
}
pub(super) fn reply() -> String {
    format!(
        r#"{{"revision":2,"secret_id":"{SECRET}","region":"fr-par","srn":"srn://secret-manager.scw.eu/regions/fr-par/secrets/{SECRET}/versions/2","status":"enabled","latest":true}}"#
    )
}
fn action(change: VersionChange) -> Action<'static> {
    Action::Version(secrets::current(), latest(), change)
}
fn inspect(selector: Selector) -> Action<'static> {
    Action::InspectVersion(rid(SECRET), selector)
}

#[test]
fn version_listing_and_alias_binding() -> Result<()> {
    let list = ListSecretVersions::request(SECRET)?
        .with(ListSecretVersions::PAGE_SIZE, 2)?
        .with(ListSecretVersions::STATUS, &["enabled", "disabled"])?;
    invalid(
        read(),
        &list,
        &page("versions", &format!("{},{}", reply(), reply())),
        ContractError::Duplicate,
    );
    let response = read().exchange(
        list,
        Method::Get,
        &format!("{}?page_size=2&status=enabled&status=disabled", base()),
        None,
        &page("versions", &reply()),
    );
    assert_eq!(response.page().and_then(Page::total), Some(1));
    for (wire, selector) in [
        ("latest", Selector::Latest(2)),
        ("latest_enabled", Selector::LatestEnabled(2)),
        ("2", Selector::Exact(2)),
    ] {
        let get = GetSecretVersion::request(SECRET, wire)?;
        read().rejects(&get, ContractError::Intent);
        let approved = inspect(selector);
        for bad in [
            reply().replace(SECRET, OTHER),
            reply().replace("/versions/2", "/versions/3"),
            reply()
                .replace("/versions/2", "/versions/3")
                .replace("revision\":2", "revision\":3"),
        ] {
            invalid(review(&approved), &get, &bad, ContractError::Scope);
        }
        let _ = review(&approved).exchange(
            get,
            Method::Get,
            &format!("{}/{wire}", base()),
            None,
            &reply(),
        );
    }
    invalid(
        review(&inspect(Selector::Latest(2))),
        &GetSecretVersion::request(SECRET, "latest")?,
        &reply().replace("true", "false"),
        ContractError::Scope,
    );
    invalid(
        review(&inspect(Selector::LatestEnabled(2))),
        &GetSecretVersion::request(SECRET, "latest_enabled")?,
        &reply().replace("enabled", "disabled"),
        ContractError::Scope,
    );
    for bad in ["0", "02", "2.0", "2e0", "+2", "-1", "latest", "2/next"] {
        review(&action(VersionChange::DeletePermanently)).rejects(
            &DeleteSecretVersion::request(SECRET, bad)?,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn version_expiration_is_not_container_ttl() -> Result<()> {
    let deadline = "2026-01-01T00:00:00Z";
    let p = Expiry {
        time: Some(Timestamp::parse(deadline)?),
        once: false,
        action: Expiration::Delete,
    };
    let approved = action(VersionChange::Update(Some(p)));
    let fields = EphemeralPropertiesInput::object()?
        .with(EphemeralPropertiesInput::EXPIRES_AT, deadline)?
        .with(EphemeralPropertiesInput::EXPIRES_ONCE_ACCESSED, false)?
        .with(EphemeralPropertiesInput::ACTION, "delete")?;
    let request = UpdateSecretVersion::request(SECRET, "2")?
        .with(UpdateSecretVersion::EPHEMERAL_PROPERTIES, &fields)?;
    let raw = r#""ephemeral_properties":{"expires_at":"2026-01-01T00:00:00Z","expires_once_accessed":false,"action":"delete"}"#;
    let out = reply().replace(r#""latest":true"#, &format!(r#""latest":true,{raw}"#));
    invalid(
        review(&approved),
        &request,
        &out.replace("delete", "disable"),
        ContractError::Scope,
    );
    review(&action(VersionChange::Update(None))).rejects(&request, ContractError::Intent);
    let _ = review(&approved).exchange(
        request,
        Method::Patch,
        &format!("{}/2", base()),
        Some(&format!("{{{raw}}}")),
        &out,
    );
    Ok(())
}

#[test]
fn revision_lifecycle_and_exclusive_recovery_window() -> Result<()> {
    let v = latest();
    let old = secrets::current();
    let disabled = Version {
        status: Status::Disabled,
        ..v
    };
    let restore = RestoreSecretVersion::request(SECRET, "2")?;
    let schedule = Version {
        status: Status::Scheduled(at(1_749_999_900)),
        ..v
    };
    let change = |before| VersionChange::Restore {
        before: at(before),
        enabled: false,
    };
    for wrong in [1_750_000_000, 1_750_604_701] {
        review(&Action::Version(old, schedule, change(wrong)))
            .rejects(&restore, ContractError::Intent);
    }
    let approved = change(1_750_604_700);
    review(&Action::Version(
        old,
        Version {
            status: Status::Deleted,
            ..v
        },
        approved,
    ))
    .rejects(&restore, ContractError::Intent);
    let response = reply().replace("enabled", "disabled");
    let _ = review(&Action::Version(old, schedule, approved)).exchange(
        restore,
        Method::Post,
        &format!("{}/2/restore", base()),
        Some("{}"),
        &response,
    );
    let _ = review(&Action::Version(old, disabled, VersionChange::Enable)).exchange(
        EnableSecretVersion::request(SECRET, "2")?,
        Method::Post,
        &format!("{}/2/enable", base()),
        Some("{}"),
        &reply(),
    );
    let disable = DisableSecretVersion::request(SECRET, "2")?;
    invalid(
        review(&action(VersionChange::Disable)),
        &disable,
        &reply(),
        ContractError::Scope,
    );
    let _ = review(&action(VersionChange::Disable)).exchange(
        disable,
        Method::Post,
        &format!("{}/2/disable", base()),
        Some("{}"),
        &response,
    );
    let delete = action(VersionChange::DeletePermanently);
    review(&delete).rejects(
        &DeleteSecretVersion::request(SECRET, "1")?,
        ContractError::Intent,
    );
    let _ = review(&delete).exchange(
        DeleteSecretVersion::request(SECRET, "2")?,
        Method::Delete,
        &format!("{}/2", base()),
        None,
        "",
    );
    Ok(())
}
