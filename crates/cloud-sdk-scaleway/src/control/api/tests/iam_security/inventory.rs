use super::*;

#[test]
fn audit_log_selection_and_stale_results() -> Result<()> {
    let path = "/iam/v1alpha1/logs";
    let item = format!(
        r#"{{"id":"{OTHER}","organization_id":"{ORG}","created_at":"{LAST}","action":"created","resource_type":"user","resource_id":"{USER}"}}"#
    );
    let _get = read().exchange(
        GetLog::request(OTHER)?,
        Method::Get,
        &format!("{path}/{OTHER}"),
        None,
        &item,
    );
    let list = ListLogs::request()?
        .with(ListLogs::ORGANIZATION_ID, ORG)?
        .with(ListLogs::CREATED_AFTER, FIRST)?
        .with(ListLogs::ACTION, "created")?
        .with(ListLogs::RESOURCE_TYPE, "user")?;
    let page = read().exchange(list,Method::Get,
        &format!("{path}?organization_id={ORG}&created_after=2024-06-01T00%3A00%3A00Z&action=created&resource_type=user"),
        None,&format!(r#"{{"logs":[{item}],"total_count":1}}"#));
    assert_eq!(page.page().and_then(Page::total), Some(1));
    read().rejects(&ListLogs::request()?, ContractError::Missing);
    read().rejects(
        &ListLogs::request()?
            .with(ListLogs::ORGANIZATION_ID, ORG)?
            .with(ListLogs::CREATED_AFTER, LAST)?
            .with(ListLogs::CREATED_BEFORE, FIRST)?,
        ContractError::Combination,
    );
    rejected_reply(read(), &GetLog::request(USER)?, &item, ContractError::Scope);
    rejected_reply(
        read(),
        &ListLogs::request()?.with(ListLogs::ORGANIZATION_ID, ORG)?,
        &format!(r#"{{"logs":[{}]}}"#, item.replace(ORG, APP)),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn permission_sets_and_grace_periods() -> Result<()> {
    let cx = Case::default();
    let page = cx.exchange(ListPermissionSets::request(ORG)?,Method::Get,
        &format!("/iam/v1alpha1/permission-sets?organization_id={ORG}"),None,
        &format!(r#"{{"permission_sets":[{{"id":"{OTHER}","name":"IAMReadOnly","scope_type":"organization","categories":["IAM"]}}],"total_count":1}}"#));
    assert_eq!(page.page().map(Page::count), Some(1));
    let periods = read().exchange(ListGracePeriods::request()?.with(ListGracePeriods::USER_ID,USER)?,
        Method::Get,&format!("/iam/v1alpha1/grace-periods?user_id={USER}"),None,
        &format!(r#"{{"grace_periods":[{{"type":"set_mfa","created_at":"{FIRST}","expires_at":"{LAST}"}}]}}"#));
    assert_eq!(
        periods
            .data()?
            .get(ListGracePeriodsResponse::GRACE_PERIODS)?
            .required()?
            .len(),
        1
    );
    read().rejects(&ListGracePeriods::request()?, ContractError::Missing);
    rejected_reply(
        read(),
        &ListGracePeriods::request()?.with(ListGracePeriods::USER_ID, USER)?,
        &format!(
            r#"{{"grace_periods":[{{"type":"set_mfa","created_at":"{LAST}","expires_at":"{FIRST}"}}]}}"#
        ),
        ContractError::Value,
    );
    cx.rejects(&ListPermissionSets::request(OTHER)?, ContractError::Scope);
    Ok(())
}

#[test]
fn exact_quota_and_locality_limits() -> Result<()> {
    let path = "/iam/v1alpha1/quota";
    let quota = r#"{"name":"instance_cores","locality_type":"zone","limits":[{"zone":"fr-par-1","limit":32},{"zone":"fr-par-2","unlimited":true}]}"#;
    let cx = Case::default();
    let _observed = cx.exchange(
        GetQuotum::request("instance_cores", ORG)?,
        Method::Get,
        &format!("{path}/instance_cores?organization_id={ORG}"),
        None,
        quota,
    );
    let page = cx.exchange(
        ListQuota::request(ORG)?.with(ListQuota::QUOTUM_NAMES, &["instance_cores"])?,
        Method::Get,
        &format!("{path}?organization_id={ORG}&quotum_names=instance_cores"),
        None,
        &format!(r#"{{"quota":[{quota}],"total_count":1}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let get = GetQuotum::request("instance_cores", ORG)?;
    rejected_reply(
        cx,
        &get,
        &quota.replace("fr-par-1", "fr-par-2"),
        ContractError::Duplicate,
    );
    rejected_reply(
        cx,
        &get,
        &quota.replace("instance_cores", "other"),
        ContractError::Scope,
    );
    rejected_reply(
        cx,
        &get,
        r#"{"name":"instance_cores","unlimited":false}"#,
        ContractError::Combination,
    );
    rejected_reply(
        cx,
        &get,
        r#"{"name":"instance_cores","limits":[{"region":"unknown","limit":2}]}"#,
        ContractError::Value,
    );
    cx.rejects(
        &ListQuota::request(ORG)?.with(ListQuota::QUOTUM_NAMES, &["same", "same"])?,
        ContractError::Duplicate,
    );
    Ok(())
}
