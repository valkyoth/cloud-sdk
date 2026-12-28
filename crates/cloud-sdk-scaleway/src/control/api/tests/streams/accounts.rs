use super::*;
use crate::control::mnq::v1beta1::nats::*;

fn metadata(
    parent: &'static str,
    key: &'static str,
) -> Result<ControlResponse<GetNatsCredentials>> {
    let r = review::<GetNatsCredentials>(StreamAction::NatsCredential {
        account: id(parent),
        credential: id(key),
    });
    Ok(approved(&r).exchange(
        GetNatsCredentials::request(key)?,
        Method::Get,
        &format!("{N}/nats-credentials/{key}"),
        None,
        &credential().replace(CRED, key).replace(ACCOUNT, parent),
    ))
}

#[test]
fn project_accounts_retain_scope_through_rename_and_delete() -> Result<()> {
    let path = format!("{N}/nats-accounts");
    let list = approved(&review::<ListNatsAccounts>(StreamAction::Inventory)).exchange(
        ListNatsAccounts::request()?
            .with(ListNatsAccounts::PROJECT_ID, PROJECT)?
            .with(ListNatsAccounts::PAGE, 1)?
            .with(ListNatsAccounts::PAGE_SIZE, 2)?
            .with(ListNatsAccounts::ORDER_BY, "name_asc")?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&page=1&page_size=2&order_by=name_asc"),
        None,
        &page("nats_accounts", &account()),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let reservations = [NatsReservation {
        retained_bytes: 100_000_000,
        replicas: 3,
    }];
    let storage = NatsStorage {
        reservations: &reservations,
        budget: 300_000_000,
    };
    assert_eq!(storage.total_bytes()?, 300_000_000);
    let issue = StreamAction::CreateNats {
        name: "workers",
        storage,
    };
    let _ = approved(&review::<CreateNatsAccount>(issue)).exchange(
        CreateNatsAccount::request("workers", PROJECT)?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"name":"workers","project_id":"{PROJECT}"}}"#)),
        &account(),
    );
    let path = format!("{path}/{ACCOUNT}");
    let _ = approved(&review::<GetNatsAccount>(StreamAction::NatsAccount(id(
        ACCOUNT,
    ))))
    .exchange(
        GetNatsAccount::request(ACCOUNT)?,
        Method::Get,
        &path,
        None,
        &account(),
    );
    let _ = approved(&review::<UpdateNatsAccount>(StreamAction::RenameNats {
        account: id(ACCOUNT),
        name: "updated",
    }))
    .exchange(
        UpdateNatsAccount::request(ACCOUNT, "updated")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"updated"}"#),
        &account().replace("workers", "updated"),
    );
    let _ = approved(&review::<DeleteNatsAccount>(StreamAction::DestroyNats(id(
        ACCOUNT,
    ))))
    .exchange(
        DeleteNatsAccount::request(ACCOUNT)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn credential_file_is_returned_only_during_issuance() -> Result<()> {
    let path = format!("{N}/nats-credentials");
    let r = review::<ListNatsCredentials>(StreamAction::NatsAccount(id(ACCOUNT)));
    let list = approved(&r).exchange(
        ListNatsCredentials::request()?
            .with(ListNatsCredentials::PROJECT_ID, PROJECT)?
            .with(ListNatsCredentials::NATS_ACCOUNT_ID, ACCOUNT)?
            .with(ListNatsCredentials::PAGE_SIZE, 1)?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&nats_account_id={ACCOUNT}&page_size=1"),
        None,
        &page("nats_credentials", &credential()),
    );
    assert_eq!(list.page().map(Page::count), Some(1));
    let granted = StreamAction::GrantFullAccess {
        account: id(ACCOUNT),
        name: "worker-1",
    };
    let file = credential().replace(
        "\"checksum\"",
        r#""credentials":{"name":"client.creds","content":"fixture\nonly\n"},"checksum""#,
    );
    let response = approved(&review::<CreateNatsCredentials>(granted)).exchange(
        CreateNatsCredentials::request(ACCOUNT, "worker-1")?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"nats_account_id":"{ACCOUNT}","name":"worker-1"}}"#
        )),
        &file,
    );
    let body = response
        .data()?
        .get(NatsCredentials::CREDENTIALS)?
        .required()?;
    assert_eq!(
        format!("{:?}", body.get(File::CONTENT)?.required()?),
        "Observed([redacted])"
    );
    let issuance = response.data()?;
    let revoke = StreamAction::Revoke {
        account: id(ACCOUNT),
        credential: id(CRED),
        observed: &issuance,
        replacement: None,
    };
    approved(&review::<DeleteNatsCredentials>(revoke)).rejects(
        &DeleteNatsCredentials::request(CRED)?,
        ContractError::Intent,
    );
    assert!(response.with_nats_credentials(id(ACCOUNT), |v| v == "fixture\nonly\n")?);

    let path = format!("{path}/{CRED}");
    let meta = metadata(ACCOUNT, CRED)?;
    let old = meta.data()?;
    let next = metadata(ACCOUNT, OTHER)?;
    let replacement = next.data()?;
    assert!(matches!(
        old.get(NatsCredentials::CREDENTIALS)?,
        Presence::Absent
    ));
    let revoke = StreamAction::Revoke {
        account: id(ACCOUNT),
        credential: id(CRED),
        observed: &old,
        replacement: Some(&replacement),
    };
    let _ = approved(&review::<DeleteNatsCredentials>(revoke)).exchange(
        DeleteNatsCredentials::request(CRED)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn amsterdam_namespace_requires_an_amsterdam_endpoint() -> Result<()> {
    let r = StreamReview::new::<GetNatsAccount>(
        project(),
        Region::NlAms,
        StreamAction::NatsAccount(id(ACCOUNT)),
    );
    let case = Case {
        locality: Locality::Regional(Region::NlAms),
        ..approved(&r)
    };
    let path = format!("/mnq/v1beta1/regions/nl-ams/nats-accounts/{ACCOUNT}");
    let _ = case.exchange(
        GetNatsAccount::request(ACCOUNT)?,
        Method::Get,
        &path,
        None,
        &account().replace("fr-par", "nl-ams"),
    );
    case.rejects_body(
        &GetNatsAccount::request(ACCOUNT)?,
        &path,
        &account().replacen("fr-par", "nl-ams", 1),
    );
    Ok(())
}

#[test]
fn no_granular_access_or_cross_account_revocation() -> Result<()> {
    let account = id(ACCOUNT);
    let read = StreamAction::NatsAccount(account);
    let request = CreateNatsCredentials::request(ACCOUNT, "worker-1")?;
    approved(&review::<CreateNatsCredentials>(read)).rejects(&request, ContractError::Intent);
    let grant = StreamAction::GrantFullAccess {
        account,
        name: "worker-1",
    };
    let r = review::<CreateNatsCredentials>(grant);
    approved(&r).rejects(
        &CreateNatsCredentials::request(OTHER, "worker-1")?,
        ContractError::Scope,
    );
    approved(&r).rejects(
        &CreateNatsCredentials::request(ACCOUNT, "other")?,
        ContractError::Scope,
    );
    Case {
        intent: Intent::default().streams(&r),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    let credentials =
        ListNatsCredentials::request()?.with(ListNatsCredentials::PROJECT_ID, PROJECT)?;
    let listing = review::<ListNatsCredentials>(read);
    approved(&listing).rejects(&credentials, ContractError::Scope);
    approved(&listing).rejects(
        &credentials.with(ListNatsCredentials::NATS_ACCOUNT_ID, OTHER)?,
        ContractError::Scope,
    );
    let meta = metadata(ACCOUNT, CRED)?;
    let old = meta.data()?;
    let foreign = metadata(CLUSTER, OTHER)?;
    let unrelated = foreign.data()?;
    let revoke = StreamAction::Revoke {
        account,
        credential: id(CRED),
        observed: &old,
        replacement: Some(&old),
    };
    approved(&review::<DeleteNatsCredentials>(revoke)).rejects(
        &DeleteNatsCredentials::request(CRED)?,
        ContractError::Intent,
    );
    let foreign = StreamAction::Revoke {
        account,
        credential: id(CRED),
        observed: &old,
        replacement: Some(&unrelated),
    };
    approved(&review::<DeleteNatsCredentials>(foreign))
        .rejects(&DeleteNatsCredentials::request(CRED)?, ContractError::Scope);
    let swapped = StreamAction::Revoke {
        account,
        credential: id(OTHER),
        observed: &old,
        replacement: None,
    };
    approved(&review::<DeleteNatsCredentials>(swapped)).rejects(
        &DeleteNatsCredentials::request(OTHER)?,
        ContractError::Scope,
    );
    let revoke = StreamAction::Revoke {
        account,
        credential: id(CRED),
        observed: &old,
        replacement: None,
    };
    approved(&review::<DeleteNatsCredentials>(revoke)).rejects(
        &DeleteNatsCredentials::request(OTHER)?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn discovery_rejects_retargeting_and_unsolicited_secret_material() -> Result<()> {
    let path = format!("{N}/nats-accounts/{ACCOUNT}");
    let query = GetNatsAccount::request(ACCOUNT)?;
    let r = review::<GetNatsAccount>(StreamAction::NatsAccount(id(ACCOUNT)));
    let item = account();
    for invalid in [
        item.replace(ACCOUNT, OTHER),
        item.replace(PROJECT, OTHER),
        item.replace("nats://", "http://"),
        item.replace("nats://", "nats://user@"),
        item.replace("4222", "4223"),
        item.replace("4222", "4222/path"),
        item.replace(".com:", ".com.example:"),
        item.replace("4222", "4222?key=value"),
        item.replace("mnq.fr-par", "mnq.nl-ams"),
        item.replace("\"name\"", r#""credentials":{},"name""#),
    ] {
        approved(&r).rejects_body(&query, &path, &invalid);
    }
    let path = format!("{N}/nats-credentials/{CRED}");
    let r = review::<GetNatsCredentials>(StreamAction::NatsCredential {
        account: id(ACCOUNT),
        credential: id(CRED),
    });
    for invalid in [
        credential().replace(CRED, OTHER),
        credential().replace(ACCOUNT, OTHER),
        credential().replace("fr-par", "nl-ams"),
        credential().replace("\"name\"", r#""project_id":"other","name""#),
        credential().replace("\"name\"", r#""credentials":{"content":"fixture"},"name""#),
        credential().replace(
            "\"name\"",
            r#""created_at":"2026-02-01T12:00:00Z","updated_at":"2026-02-01T11:00:00Z","name""#,
        ),
    ] {
        approved(&r).rejects_body(&GetNatsCredentials::request(CRED)?, &path, &invalid);
    }
    Ok(())
}

#[test]
fn replicas_apply_to_budget_even_without_a_stream_api() -> Result<()> {
    for (bytes, replicas, budget, error) in [
        (100_000_001, 3, u64::MAX, ContractError::Limit),
        (16, 3, 47, ContractError::Limit),
        (u64::MAX, 2, u64::MAX, ContractError::Limit),
        (32, 0, u64::MAX, ContractError::Value),
    ] {
        let reservations = [NatsReservation {
            retained_bytes: bytes,
            replicas,
        }];
        let storage = NatsStorage {
            reservations: &reservations,
            budget,
        };
        let action = StreamAction::CreateNats {
            name: "workers",
            storage,
        };
        approved(&review::<CreateNatsAccount>(action))
            .rejects(&CreateNatsAccount::request("workers", PROJECT)?, error);
    }
    Ok(())
}
