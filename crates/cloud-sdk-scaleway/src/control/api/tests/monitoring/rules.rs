use super::*;
use r::*;

#[test]
fn reject_mailbox_injection_and_unapproved_receiver_changes() -> Result<()> {
    let m = super::alerts::manager(true)?;
    let v = m.data()?;
    for bad in [
        "x@example.test\r\nBcc: other@example.test",
        "two@example.test,b@example.test",
        "x@-a.example",
        "bad..dots@example.test",
        "Display <x@example.test>",
        "x@a\n.test",
    ] {
        let mail = ContactPointEmailInput::object()?.with(ContactPointEmailInput::TO, bad)?;
        cx(&review::<CreateContactPoint>(Action::Contact(
            &v, bad, false,
        )))
        .rejects(
            &CreateContactPoint::request(PROJECT, &mail, false)?,
            ContractError::Value,
        );
    }
    let email = "one@example.test";
    let mail = ContactPointEmailInput::object()?.with(ContactPointEmailInput::TO, email)?;
    let req = UpdateContactPoint::request(PROJECT, &mail, true)?;
    cx(&review::<UpdateContactPoint>(Action::Contact(
        &v, email, false,
    )))
    .rejects(&req, ContractError::Intent);
    cx(&review::<UpdateContactPoint>(Action::Contact(
        &v,
        "other@example.test",
        true,
    )))
    .rejects(&req, ContractError::Scope);
    Ok(())
}

#[test]
fn empty_rules_targets_every_rule_and_delta_may_omit_unchanged_rules() -> Result<()> {
    let path = format!("{R}/alert-manager");
    let selected = [id(RULE), id(OTHER)];
    let approval = review::<EnableAlertRules>(Action::Rules(Rules::Selected(&selected)));
    cx(&approval).rejects(
        &EnableAlertRules::request(PROJECT, &[])?,
        ContractError::Intent,
    );
    cx(&approval).rejects(
        &EnableAlertRules::request(PROJECT, &[RULE, RULE])?,
        ContractError::Duplicate,
    );
    let enabled = cx(&approval).exchange(
        EnableAlertRules::request(PROJECT, &[RULE, OTHER])?,
        Method::Post,
        &format!("{path}/enable-alert-rules"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","rule_ids":["{RULE}","{OTHER}"]}}"#
        )),
        &format!(r#"{{"enabled_rule_ids":["{RULE}"]}}"#),
    );
    assert_eq!(
        enabled
            .data()?
            .get(EnableAlertRulesResponse::ENABLED_RULE_IDS)?
            .required()?
            .len(),
        1
    );
    let _ = cx(&review::<DisableAlertRules>(Action::Rules(Rules::All))).exchange(
        DisableAlertRules::request(PROJECT, &[])?,
        Method::Post,
        &format!("{path}/disable-alert-rules"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","rule_ids":[]}}"#)),
        r#"{"disabled_rule_ids":[]}"#,
    );
    Ok(())
}

#[test]
fn filtered_alerts_and_rule_counts_observe_the_selected_source() -> Result<()> {
    let source = source("scaleway")?;
    let view = source.data()?;
    let r = review::<ListAlerts>(Action::Alerts(&view));
    let req = ListAlerts::request(PROJECT)?
        .with(ListAlerts::RULE_STATUS, "enabled")?
        .with(ListAlerts::IS_PRECONFIGURED, true)?
        .with(ListAlerts::STATE, "pending")?
        .with(ListAlerts::DATA_SOURCE_ID, SOURCE)?;
    let row = format!(
        r#"{{"region":"fr-par","name":"cpu","rule":"cpu > 90","duration":"1h2m3s4ms","preconfigured":true,"rule_status":"enabled","state":"pending","data_source_id":"{SOURCE}","annotations":{{"summary":"busy"}},"preconfigured_data":{{"preconfigured_rule_id":"{RULE}","display_name":"CPU","product_name":"instance","product_family":"compute"}}}}"#
    );
    let alerts=cx(&r).exchange(req,Method::Get,&format!("{R}/alerts?project_id={PROJECT}&rule_status=enabled&is_preconfigured=true&state=pending&data_source_id={SOURCE}"),None,
        &page("alerts",&row));
    assert!(alerts.page().is_none());
    cx(&r).rejects(
        &ListAlerts::request(PROJECT)?.with(ListAlerts::DATA_SOURCE_ID, OTHER)?,
        ContractError::Scope,
    );
    let _=cx(&review::<GetRulesCount>(Action::Inspect)).exchange(GetRulesCount::request(PROJECT)?,
        Method::Get,&format!("{R}/rules/count?project_id={PROJECT}"),None,
        &format!(r#"{{"rules_count_by_datasource":[{{"data_source_id":"{SOURCE}","data_source_name":"orders","rules_count":3}}],"preconfigured_rules_count":2,"custom_rules_count":1}}"#));
    Ok(())
}
