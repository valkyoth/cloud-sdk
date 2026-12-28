use super::*;
use crate::endpoint::CockpitKind;
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp, MAX_SCOPE_VALUE_BYTES};
use r::*;

pub(super) const TID: &str = "test-token-id";

pub(super) fn token_row(scopes: &str, issued: bool) -> String {
    let key = if issued { r#""fixture-only""# } else { "null" };
    format!(
        r#"{{"id":"{TID}","name":"orders","project_id":"{PROJECT}","region":"fr-par","scopes":[{scopes}],"secret_key":{key}}}"#
    )
}

pub(super) fn issue(grant: Grant, wire: &str) -> Result<ControlResponse<CreateToken>> {
    let expected =
        format!(r#"{{"project_id":"{PROJECT}","name":"orders","token_scopes":["{wire}"]}}"#);
    Ok(cx(&review::<CreateToken>(Action::IssueToken(
        "orders",
        &[grant],
    )))
    .exchange(
        CreateToken::request(PROJECT, "orders", &[grant.as_str()])?,
        Method::Post,
        &format!("{R}/tokens"),
        Some(&expected),
        &token_row(&format!(r#""{wire}""#), true),
    ))
}

#[test]
fn permissions_are_exact_sets_and_replacement_drops_old_product_approval() -> Result<()> {
    let approved = [Grant::ReadMetrics, Grant::LogsRules];
    let decision = review::<CreateToken>(Action::IssueToken("orders", &approved));
    let case = cx(&decision);
    for (scopes, error) in [
        (&["unknown_scope"][..], ContractError::Value),
        (&[][..], ContractError::Value),
        (
            &["read_only_metrics", "read_only_metrics"][..],
            ContractError::Duplicate,
        ),
        (
            &["read_only_metrics", "full_access_alert_manager"][..],
            ContractError::Intent,
        ),
        (&["read_only_metrics"][..], ContractError::Intent),
    ] {
        case.rejects(&CreateToken::request(PROJECT, "orders", scopes)?, error);
    }
    let req = CreateToken::request(
        PROJECT,
        "orders",
        &["read_only_metrics", "full_access_logs_rules"],
    )?;
    Case {
        intent: case.intent.accept_contract(),
        ..case
    }
    .rejects(&req, ContractError::Intent);
    Case {
        intent: Intent::default().monitoring(&decision),
        ..case
    }
    .rejects(&req, ContractError::Intent);
    Case {
        locality: Locality::Regional(Region::NlAms),
        ..case
    }
    .rejects(&req, ContractError::Scope);
    cx(&review::<ListTokens>(Action::Inspect)).rejects(&req, ContractError::Intent);
    let response=case.exchange(req,Method::Post,&format!("{R}/tokens"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"orders","token_scopes":["read_only_metrics","full_access_logs_rules"]}}"#)),
        &token_row(r#""full_access_logs_rules","read_only_metrics""#,true));
    assert_eq!(response.data()?.get(Token::SCOPES)?.required()?.len(), 2);
    Ok(())
}

#[test]
fn read_only_inventory_never_recovers_credentials_and_delete_binds_the_token() -> Result<()> {
    let row = token_row(r#""read_only_logs","write_only_logs""#, false);
    let list=cx(&review::<ListTokens>(Action::Inspect)).exchange(
        ListTokens::request(PROJECT)?.with(ListTokens::TOKEN_SCOPES,&["read_only_logs","write_only_logs"])?.with(ListTokens::PAGE,1)?.with(ListTokens::PAGE_SIZE,2)?,
        Method::Get,&format!("{R}/tokens?project_id={PROJECT}&token_scopes=read_only_logs&token_scopes=write_only_logs&page=1&page_size=2"),
        None,&page("tokens",&row));
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let token = cx(&review::<GetToken>(Action::GetToken(ok(
        ResourceName::new(TID),
    ))))
    .exchange(
        GetToken::request(TID)?,
        Method::Get,
        &format!("{R}/tokens/{TID}"),
        None,
        &row,
    );
    let old = token.data()?;
    assert!(matches!(old.get(Token::SECRET_KEY)?, Presence::Null));
    let r = review::<DeleteToken>(Action::RevokeToken(&old));
    cx(&r).rejects(&DeleteToken::request("other")?, ContractError::Scope);
    let _ = cx(&r).exchange(
        DeleteToken::request(TID)?,
        Method::Delete,
        &format!("{R}/tokens/{TID}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn checked_source_grants_bind_to_a_single_c7_generation() -> Result<()> {
    let tenant = ok(ProjectId::new(PROJECT));
    let existing = source("custom")?;
    let v = existing.data()?;
    let target = Target::source(&v, tenant, Region::FrPar, id(SOURCE), Grant::WriteMetrics)?;
    assert_eq!(target.grant(), Grant::WriteMetrics);
    assert_eq!(
        Target::source(&v, tenant, Region::NlAms, id(SOURCE), Grant::WriteMetrics).err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        Target::source(&v, tenant, Region::FrPar, id(OTHER), Grant::WriteMetrics).err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        Target::source(&v, tenant, Region::FrPar, id(SOURCE), Grant::ReadLogs).err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        Target::source(
            &source("scaleway")?.data()?,
            tenant,
            Region::FrPar,
            id(SOURCE),
            Grant::WriteMetrics
        )
        .err(),
        Some(ContractError::Intent)
    );
    let now = CredentialTimestamp::from_seconds(15);
    let mut host = [0; 253];
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    assert!(matches!(
        issue(Grant::ReadMetrics, "read_only_metrics")?.into_cockpit_credentials(
            target,
            "orders",
            &mut host,
            &mut audience,
            None,
            now
        ),
        Err(ContractError::Intent)
    ));
    let lifetime = ok(CredentialLifetime::from_expires_in(now, 120, 30));
    let owner = issue(Grant::WriteMetrics, "write_only_metrics")?.into_cockpit_credentials(
        target,
        "orders",
        &mut host,
        &mut audience,
        Some(lifetime),
        now,
    )?;
    assert!(!format!("{owner:?}").contains("fixture-only"));
    for (where_, signal, key, allowed) in [
        (Region::FrPar, CockpitKind::Metrics, SOURCE, true),
        (Region::FrPar, CockpitKind::Logs, SOURCE, false),
        (Region::FrPar, CockpitKind::Metrics, OTHER, false),
        (Region::NlAms, CockpitKind::Metrics, SOURCE, false),
    ] {
        let mut scratch = [0; 253];
        let mut value = [0; MAX_SCOPE_VALUE_BYTES];
        let destination = ok(Destination::cockpit(
            tenant,
            where_,
            signal,
            id(key),
            &mut scratch,
        ));
        let scope = ok(ok(destination.authentication(&mut value)).credential_scope());
        assert_eq!(owner.snapshot(scope, now).is_ok(), allowed);
    }
    let snapshot = ok(owner.snapshot(owner.scope(), now));
    ok(owner.revoke());
    assert!(snapshot.reserve_dispatch(owner.scope(), now).is_err());
    Ok(())
}

#[test]
fn independent_scope_spellings_follow_the_source() -> Result<()> {
    for (g, wire) in [
        (Grant::ReadMetrics, "read_only_metrics"),
        (Grant::ReadLogs, "read_only_logs"),
        (Grant::ReadTraces, "read_only_traces"),
        (Grant::WriteMetrics, "write_only_metrics"),
        (Grant::WriteLogs, "write_only_logs"),
        (Grant::WriteTraces, "write_only_traces"),
        (Grant::MetricsRules, "full_access_metrics_rules"),
        (Grant::LogsRules, "full_access_logs_rules"),
        (Grant::AlertManager, "full_access_alert_manager"),
    ] {
        let _ = issue(g, wire)?;
    }
    Ok(())
}
