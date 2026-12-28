use super::*;
use r::*;

pub(super) fn state(enabled: bool, managed: bool) -> String {
    let url = if enabled {
        format!(r#""https://{MANAGER}.alertmanager.cockpit.fr-par.scw.cloud""#)
    } else {
        String::from("null")
    };
    format!(
        r#"{{"project_id":"{PROJECT}","alert_manager_enabled":{enabled},"managed_alerts_enabled":{managed},"alert_manager_url":{url},"region":"fr-par","srn":"srn://cockpit.scw.eu/regions/fr-par/projects/{PROJECT}/alert-manager"}}"#
    )
}

pub(super) fn manager(enabled: bool) -> Result<ControlResponse<GetAlertManager>> {
    Ok(cx(&review::<GetAlertManager>(Action::Inspect)).exchange(
        GetAlertManager::request(PROJECT)?,
        Method::Get,
        &format!("{R}/alert-manager?project_id={PROJECT}"),
        None,
        &state(enabled, false),
    ))
}

#[test]
fn manager_lifecycle_does_not_conflate_test_notifications_and_deletion() -> Result<()> {
    let body = format!(r#"{{"project_id":"{PROJECT}"}}"#);
    let initial = manager(false)?;
    let start = initial.data()?;
    let base = format!("{R}/alert-manager");
    let enabled = cx(&review::<EnableAlertManager>(Action::EnableManager(&start))).exchange(
        EnableAlertManager::request(PROJECT)?,
        Method::Post,
        &format!("{base}/enable"),
        Some(&body),
        &state(true, false),
    );
    let live = enabled.data()?;
    let legacy = review::<EnableManagedAlerts>(Action::Managed(&live, true));
    cx(&legacy).rejects(
        &EnableManagedAlerts::request(PROJECT)?,
        ContractError::Intent,
    );
    let managed = cx(&legacy.legacy()).exchange(
        EnableManagedAlerts::request(PROJECT)?,
        Method::Post,
        &format!("{base}/managed-alerts/enable"),
        Some(&body),
        &state(true, true),
    );
    let m = managed.data()?;
    let _ = cx(&review::<TriggerTestAlert>(Action::NotifyAll(&m))).exchange(
        TriggerTestAlert::request(PROJECT)?,
        Method::Post,
        &format!("{base}/trigger-test-alert"),
        Some(&body),
        "",
    );
    let _ = cx(&review::<DisableManagedAlerts>(Action::Managed(&m, false)).legacy()).exchange(
        DisableManagedAlerts::request(PROJECT)?,
        Method::Post,
        &format!("{base}/managed-alerts/disable"),
        Some(&body),
        &state(true, false),
    );
    cx(&review::<DisableAlertManager>(Action::Managed(
        &live, false,
    )))
    .rejects(
        &DisableAlertManager::request(PROJECT)?,
        ContractError::Intent,
    );
    let _ = cx(&review::<DisableAlertManager>(Action::DisableAndClear(
        &live,
    )))
    .exchange(
        DisableAlertManager::request(PROJECT)?,
        Method::Post,
        &format!("{base}/disable"),
        Some(&body),
        &state(false, false),
    );
    Ok(())
}

#[test]
fn alert_manager_grant_requires_the_exact_enabled_manager_uuid() -> Result<()> {
    use cloud_sdk::authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES};
    let project = ok(ProjectId::new(PROJECT));
    let m = manager(true)?;
    let v = m.data()?;
    assert_eq!(
        Target::manager(&v, project, Region::FrPar, id(SOURCE)).err(),
        Some(ContractError::Scope)
    );
    let target = Target::manager(&v, project, Region::FrPar, id(MANAGER))?;
    let mut host = [0; 253];
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let owner = super::tokens::issue(Grant::AlertManager, "full_access_alert_manager")?
        .into_cockpit_credentials(
            target,
            "orders",
            &mut host,
            &mut audience,
            None,
            CredentialTimestamp::from_seconds(1),
        )?;
    ok(owner.revoke());
    Ok(())
}

#[test]
fn single_recipient_and_explicit_resolved_flag() -> Result<()> {
    let m = manager(true)?;
    let v = m.data()?;
    let to = "ops+eu@example.test";
    let mail = ContactPointEmailInput::object()?.with(ContactPointEmailInput::TO, to)?;
    let path = format!("{R}/alert-manager/contact-points");
    let details = format!(r#""email":{{"to":"{to}"}}"#);
    let point = |resolved| {
        format!(r#"{{{details},"region":"fr-par","send_resolved_notifications":{resolved}}}"#)
    };
    let body = |resolved| {
        format!(
            r#"{{"project_id":"{PROJECT}",{details},"send_resolved_notifications":{resolved}}}"#
        )
    };
    let _ = cx(&review::<CreateContactPoint>(Action::Contact(
        &v, to, false,
    )))
    .exchange(
        CreateContactPoint::request(PROJECT, &mail, false)?,
        Method::Post,
        &path,
        Some(&body(false)),
        &point(false),
    );
    let response=cx(&review::<ListContactPoints>(Action::Inspect)).exchange(
        ListContactPoints::request(PROJECT)?.with(ListContactPoints::PAGE_SIZE,5)?,Method::Get,&format!("{path}?project_id={PROJECT}&page_size=5"),None,
        &format!(r#"{{"contact_points":[{}],"total_count":1,"has_additional_receivers":false,"has_additional_contact_points":true}}"#,point(false)));
    assert_eq!(response.page().and_then(Page::total), Some(1));
    let _ = cx(&review::<UpdateContactPoint>(Action::Contact(&v, to, true))).exchange(
        UpdateContactPoint::request(PROJECT, &mail, true)?,
        Method::Patch,
        &path,
        Some(&body(true)),
        &point(true),
    );
    let _ = cx(&review::<DeleteContactPoint>(Action::RemoveContact(&v, to))).exchange(
        DeleteContactPoint::request(PROJECT, &mail)?,
        Method::Post,
        &format!("{path}/delete"),
        Some(&format!(r#"{{"project_id":"{PROJECT}",{details}}}"#)),
        "",
    );
    Ok(())
}
