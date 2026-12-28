use super::*;
use adt::*;

fn rule(status: &str) -> String {
    format!(r#"{{"id":"{EVENT}","name":"example","region":"fr-par","status":"{status}"}}"#)
}

#[test]
fn enabled_disabled_and_replaced_selections_bind_ids_and_status() -> Result<()> {
    let ids = [ok(ResourceId::new(EVENT))];
    macro_rules! selection {
        ($op:ty,$method:ident,$path:literal,$ids:literal,$key:literal,$status:literal) => {
            let review = review::<$op>(AuditChange::Rules(&ids));
            let _ = change(&review).exchange(
                <$op>::request(ORG, &[EVENT])?,
                Method::$method,
                &format!("{TRAIL}/{}", $path),
                Some(&format!(
                    r#"{{"organization_id":"{ORG}","{}":["{EVENT}"]}}"#,
                    $ids
                )),
                &format!(r#"{{"{}":[{}]}}"#, $key, rule($status)),
            );
        };
    }
    selection!(
        SetEnabledAlertRules,
        Patch,
        "alert-rules",
        "enabled_alert_rule_ids",
        "alert_rules",
        "enabled"
    );
    selection!(
        SetEnabledCustomAlertRules,
        Put,
        "custom-alert-rules",
        "enabled_custom_alert_rule_ids",
        "custom_alert_rules",
        "enabled"
    );
    selection!(
        EnableAlertRules,
        Post,
        "enable-alert-rules",
        "alert_rule_ids",
        "alert_rules",
        "enabling"
    );
    selection!(
        EnableCustomAlertRules,
        Post,
        "enable-custom-alert-rules",
        "custom_alert_rule_ids",
        "custom_alert_rules",
        "enabled"
    );
    selection!(
        DisableAlertRules,
        Post,
        "disable-alert-rules",
        "alert_rule_ids",
        "alert_rules",
        "disabling"
    );
    selection!(
        DisableCustomAlertRules,
        Post,
        "disable-custom-alert-rules",
        "custom_alert_rule_ids",
        "custom_alert_rules",
        "disabled"
    );
    Ok(())
}

#[test]
fn a_complete_disable_needs_a_distinct_review_bound_to_its_family() -> Result<()> {
    let ids = [ok(ResourceId::new(EVENT))];
    let choice = review::<SetEnabledAlertRules>(AuditChange::Rules(&ids));
    let clear = review::<SetEnabledAlertRules>(AuditChange::DisableAll);
    let select = SetEnabledAlertRules::request(ORG, &[EVENT])?;
    let empty = SetEnabledAlertRules::request(ORG, &[])?;
    change(&choice).rejects(&empty, ContractError::Intent);
    change(&choice).rejects(
        &SetEnabledAlertRules::request(ORG, &[EVENT, EVENT])?,
        ContractError::Duplicate,
    );
    change(&choice).rejects(
        &SetEnabledCustomAlertRules::request(ORG, &[EVENT])?,
        ContractError::Intent,
    );
    change(&choice).rejects(
        &SetEnabledAlertRules::request(ORG, &[PROJECT])?,
        ContractError::Intent,
    );
    change(&clear).rejects(&select, ContractError::Intent);
    let _ = change(&clear).exchange(
        empty,
        Method::Patch,
        &format!("{TRAIL}/alert-rules"),
        Some(&format!(
            r#"{{"organization_id":"{ORG}","enabled_alert_rule_ids":[]}}"#
        )),
        r#"{"alert_rules":[]}"#,
    );
    Ok(())
}

#[test]
fn list_operations_require_scoped_identity_when_echoed() -> Result<()> {
    let item = rule("enabled");
    let list = format!(r#"{{"alert_rules":[{item}],"total_count":1}}"#);
    let _ = scoped().exchange(
        ListAlertRules::request(ORG)?,
        Method::Get,
        &list_path("alert-rules"),
        None,
        &list,
    );
    let _ = scoped().exchange(
        ListCustomAlertRules::request(ORG)?,
        Method::Get,
        &list_path("custom-alert-rules"),
        None,
        &list.replace("alert_rules", "custom_alert_rules"),
    );
    let path = format!("{TRAIL}/custom-alert-rules/{EVENT}");
    let get = GetCustomAlertRule::request(EVENT)?;
    let result = format!(
        r#"{{"srn":"srn://audit-trail.scw.eu/regions/fr-par/custom-alert-rules/{EVENT}","id":"{EVENT}","region":"fr-par"}}"#
    );
    for other in [
        result.replace("fr-par", "nl-ams"),
        result.replacen(EVENT, PROJECT, 1),
        result.replace("custom-alert-rules", "export-jobs"),
        result.replace(EVENT, ORG),
    ] {
        scoped().rejects_body(&get, &path, &other);
    }
    let _ = scoped().exchange(get, Method::Get, &path, None, &result);
    Ok(())
}

#[test]
fn custom_rule_validation_never_runs_cel_locally_or_grants_activation() -> Result<()> {
    let predicate = AuditChange::Predicate("true", "60s", 2);
    let script = review::<TestCustomAlertRule>(predicate);
    let draft = review::<CreateCustomAlertRule>(predicate);
    let values = r#""query":"true","evaluation_window":"60s","occurrences":2"#;
    let test = TestCustomAlertRule::request(ORG, "true", "60s", 2)?;
    change(&draft).rejects(&test, ContractError::Intent);
    let _ = change(&script).exchange(
        test,
        Method::Post,
        &format!("{TRAIL}/test-custom-alert-rule"),
        Some(&format!(r#"{{"organization_id":"{ORG}",{values}}}"#)),
        r#"{"firing":false}"#,
    );
    let path = format!("{TRAIL}/custom-alert-rules");
    let new = CreateCustomAlertRule::request(ORG, "example", "true", "60s", 2)?;
    let _ = change(&draft).exchange(
        new,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"organization_id":"{ORG}","name":"example",{values}}}"#
        )),
        &format!(r#"{{"id":"{EVENT}","name":"example","region":"fr-par",{values}}}"#),
    );
    let id = ok(ResourceId::new(EVENT));
    let edit = review::<UpdateCustomAlertRule>(AuditChange::Rule(id));
    let delete = review::<DeleteCustomAlertRule>(AuditChange::Rule(id));
    let route = format!("{path}/{EVENT}");
    let patch = UpdateCustomAlertRule::request(EVENT)?;
    change(&edit).rejects(&patch, ContractError::Value);
    let _ = change(&edit).exchange(
        patch.with(UpdateCustomAlertRule::NAME, "example")?,
        Method::Patch,
        &route,
        Some(r#"{"name":"example"}"#),
        &rule("enabled"),
    );
    let _ = change(&delete).exchange(
        DeleteCustomAlertRule::request(EVENT)?,
        Method::Delete,
        &route,
        None,
        "",
    );
    Ok(())
}

#[test]
fn zero_and_overlong_predicate_reviews_reject() -> Result<()> {
    use ContractError::{Limit, Value};
    for (period, count, error) in [
        ("1s", 0, Value),
        ("0s", 1, Value),
        ("604800.001s", 1, Limit),
    ] {
        let plan = review::<TestCustomAlertRule>(AuditChange::Predicate("x", period, count));
        change(&plan).rejects(
            &TestCustomAlertRule::request(ORG, "x", period, count)?,
            error,
        );
    }
    Ok(())
}
