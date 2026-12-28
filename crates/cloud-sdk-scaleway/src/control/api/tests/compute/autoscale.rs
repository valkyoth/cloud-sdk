use super::super::super::autoscaling::v1alpha2::api::*;
use super::*;

mod invalid;
mod polling;
use ComputeEffect::*;
use GroupScalingPolicyScalingPolicyCpuTarget as Cpu;
use GroupScalingPolicyScalingPolicyFixedSize as Fixed;
use GroupScalingPolicyScalingPolicyMemoryTarget as Memory;
use LoadBalancerConfigurationSpec as Balance;
use LoadBalancerConfigurationSpecAutoHealing as Healing;
use LoadBalancerConfigurationSpecBackend as Backend;
use ScalingPolicySpec as Policy;

const API: &str = "/autoscaling/v1alpha2/zones/fr-par-1";
const LB: &str = "55555555-5555-4555-8555-555555555555";
const BACKEND: &str = "66666666-6666-4666-8666-666666666666";
const CPU: &str = r#"{"minimum_size":2,"maximum_size":8,"scale_out_cooldown":"2.5s","cpu_target":{"target_avg_percent":30}}"#;

fn body(status: &str, policy: &str, extra: &str) -> String {
    format!(
        concat!(
            r#"{{{},"name":"workers","template_id":"{}","status":"{}","current_size":2,"target_size":2,"open_alerts":[],"#,
            r#""last_scale_out_at":"2026-03-31T23:59:59.75Z","scaling_policy":{}{}}}"#
        ),
        zonal(),
        OTHER,
        status,
        policy,
        extra
    )
}

fn read(status: &str) -> Result<ControlResponse<GetGroup>> {
    Ok(case().exchange(
        GetGroup::request(ID)?,
        Method::Get,
        &format!("{API}/groups/{ID}"),
        None,
        &body(status, CPU, ""),
    ))
}

#[test]
fn group_scope_and_fractional_cooldown_rollover() -> Result<()> {
    use crate::wire::scalar::Timestamp;
    let group = read("active")?;
    assert_eq!(group.scale_in_ready_at()?, None);
    assert_eq!(
        group.scale_out_ready_at()?,
        Some(Timestamp::parse("2026-04-01T00:00:02.25Z")?)
    );
    assert!(
        group
            .data()?
            .get(Group::TEMPLATE_ID)?
            .required()?
            .inspect(|s| s == OTHER)?
    );
    Ok(())
}

#[test]
fn token_pages_and_one_of_two_alert_selectors() -> Result<()> {
    let list = ListGroups::request(PROJECT)?
        .with(ListGroups::ORDER_BY, "created_at_desc")?
        .with(ListGroups::TEMPLATE_ID, OTHER)?
        .with(ListGroups::PAGE_SIZE, 10)?
        .with(ListGroups::LOAD_BALANCER_ID, LB)?
        .with(ListGroups::PAGE_TOKEN, "after+/=")?;
    let path = format!(
        "{API}/groups?order_by=created_at_desc&page_size=10&page_token=after%2B%2F%3D&project_id={PROJECT}&template_id={OTHER}&load_balancer_id={LB}"
    );
    let summary = format!(
        r#"{{{},"status":"active","template_id":"{OTHER}","load_balancer_id":"{LB}","minimum_size":2,"maximum_size":8}}"#,
        zonal()
    );
    let groups = case().exchange(
        list,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"group_summaries":[{summary}],"next_page_token":"next","total_count":11}}"#),
    );
    assert_eq!(groups.page().and_then(Page::total), Some(11));
    let alerts = format!(
        r#"{{"alerts":[{{"group_id":"{ID}","type":"quotas_exceeded","opened_at":"2026-01-01T00:00:00Z","closed_at":null}}],"next_page_token":null,"total_count":1}}"#
    );
    let response = case().exchange(
        ListAlerts::request()?
            .with(ListAlerts::GROUP_ID, ID)?
            .with(ListAlerts::PAGE_SIZE, 5)?,
        Method::Get,
        &format!("{API}/alerts?page_size=5&group_id={ID}"),
        None,
        &alerts,
    );
    assert_eq!(response.page().map(Page::count), Some(1));
    let _ = case().exchange(
        ListAlerts::request()?.with(ListAlerts::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{API}/alerts?project_id={PROJECT}"),
        None,
        &alerts,
    );
    let _ = case().exchange(
        ListServers::request(ID)?.with(ListServers::PAGE_TOKEN, "next")?,
        Method::Get,
        &format!("{API}/servers?group_id={ID}&page_token=next"),
        None,
        &format!(r#"{{"servers":[{{"server_id":"{OTHER}"}}],"total_count":1}}"#),
    );
    Ok(())
}

#[test]
fn experimental_logs_need_both_decisions_and_calendar_ordering() -> Result<()> {
    let logs = ListLogs::request(ID)?
        .with(ListLogs::START_TIME, "2026-02-01T10:00:00+02:00")?
        .with(ListLogs::END_TIME, "2026-02-01T09:00:00Z")?;
    case().rejects(&logs, ContractError::Intent);
    Case {
        intent: Intent::default().experimental(),
        ..case()
    }
    .rejects(&logs, ContractError::Intent);
    let experimental = Case {
        intent: Intent::default().sensitive().experimental(),
        ..case()
    };
    let path = format!(
        "{API}/logs?group_id={ID}&start_time=2026-02-01T10%3A00%3A00%2B02%3A00&end_time=2026-02-01T09%3A00%3A00Z"
    );
    let result = experimental.exchange(logs,Method::Get,&path,None,
        r#"{"logs":[{"timestamp":"2026-02-01T08:30:00Z","level":"info","message":"example"}],"total_count":1}"#);
    let view = result.data()?.get(ListLogsResponse::LOGS)?.required()?;
    assert_eq!(
        format!(
            "{:?}",
            view.iter()
                .next()
                .ok_or(ContractError::Missing)??
                .get(Log::MESSAGE)?
                .required()?
        ),
        "Observed([redacted])"
    );
    experimental.rejects(
        &ListLogs::request(ID)?
            .with(ListLogs::START_TIME, "2026-02-01T10:00:00-03:00")?
            .with(ListLogs::END_TIME, "2026-02-01T12:00:00Z")?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn quickstart_group_delegates_metrics_backend_membership_and_healing() -> Result<()> {
    let target = Cpu::object()?.with(Cpu::TARGET_AVG_PERCENT, 30)?;
    let policy = Policy::object()?
        .with(Policy::MINIMUM_SIZE, 2)?
        .with(Policy::MAXIMUM_SIZE, 8)?
        .with(Policy::CPU_TARGET, &target)?
        .with(Policy::SCALE_OUT_COOLDOWN, "2.5s")?;
    let healing = Healing::object()?
        .with(Healing::ENABLED, true)?
        .with(Healing::GRACE_PERIOD, "300s")?;
    let backend = Backend::object()?
        .with(Backend::BACKEND_ID, BACKEND)?
        .with(Backend::ADDRESS_FAMILY, "ipv4")?
        .with(Backend::PRIVATE_NETWORK_ID, ID)?;
    let entries = [&backend];
    let load = Balance::object()?
        .with(Balance::LOAD_BALANCER_ID, LB)?
        .with(Balance::BACKENDS, &entries)?
        .with(Balance::AUTO_HEALING, &healing)?;
    let create = CreateGroup::request(PROJECT, "workers", OTHER, &policy)?
        .with(CreateGroup::LOAD_BALANCER_CONFIGURATION_SPEC, &load)?;
    let review = review::<CreateGroup>(&[]).capacity(OTHER, 8);
    write(&review).rejects(&create, ContractError::Intent);
    write(&review.effects(&[ManagedScaling, NetworkPolicy]))
        .rejects(&create, ContractError::Intent);
    let approve = review.effects(&[ManagedScaling, NetworkPolicy, Replace]);
    let currency = ok(CurrencyCode::new("EUR"));
    assert!(approve.capacity_cost(currency, 2, 12, 4, 100).is_ok());
    assert_eq!(
        approve.capacity_cost(currency, 2, 12, 4, 99).err(),
        Some(ContractError::Limit)
    );
    assert_eq!(
        approve
            .capacity_cost(currency, 2, u128::MAX, 0, u128::MAX)
            .err(),
        Some(ContractError::Limit)
    );
    let config = format!(
        concat!(
            r#"{{"load_balancer_id":"{}","backends":[{{"backend_id":"{}","address_family":"ipv4","private_network_id":"{}"}}],"#,
            r#""auto_healing":{{"enabled":true,"grace_period":"300s"}}}}"#
        ),
        LB, BACKEND, ID
    );
    let _ = write(&approve).exchange(create, Method::Post, &format!("{API}/groups"),
        Some(&format!(concat!(
            r#"{{"project_id":"{}","name":"workers","template_id":"{}","scaling_policy_spec":{},"#,
            r#""load_balancer_configuration_spec":{}}}"#),PROJECT,OTHER,CPU,config)),
        &body("scaling_out",CPU,&format!(r#","load_balancer_configuration":{config}"#)));
    Ok(())
}

#[test]
fn patch_memory_fixed_and_explicit_disable_then_refresh_or_cascade() -> Result<()> {
    let current = read("active")?;
    let path = format!("{API}/groups/{ID}");
    let evidence = review::<UpdateGroup>(&[ID])
        .group(&current)
        .capacity(OTHER, 8);
    let memory = Memory::object()?.with(Memory::TARGET_AVG_PERCENT, 60)?;
    let policy = Policy::object()?
        .with(Policy::MEMORY_TARGET, &memory)?
        .with(Policy::SCALE_IN_STEP, 1)?
        .with(Policy::SCALE_OUT_STEP, 2)?;
    let _ = write(&evidence).exchange(
        UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC,&policy)?,
        Method::Patch, &path, Some(r#"{"scaling_policy_spec":{"scale_in_step":1,"scale_out_step":2,"memory_target":{"target_avg_percent":60}}}"#),
        &body("active",r#"{"minimum_size":2,"maximum_size":8,"memory_target":{"target_avg_percent":60}}"#,""));
    let fixed = Fixed::object()?.with(Fixed::SIZE, 2)?;
    let policy = Policy::object()?.with(Policy::FIXED_SIZE, &fixed)?;
    let disable = Balance::object()?.with(Balance::LOAD_BALANCER_ID, "")?;
    let _ = write(&evidence.effects(&[NetworkPolicy,Replace])).exchange(
        UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC,&policy)?
            .with(UpdateGroup::LOAD_BALANCER_CONFIGURATION_SPEC,&disable)?,
        Method::Patch,&path,Some(r#"{"scaling_policy_spec":{"fixed_size":{"size":2}},"load_balancer_configuration_spec":{"load_balancer_id":""}}"#),
        &body("active",r#"{"minimum_size":2,"maximum_size":8,"fixed_size":{"size":2}}"#,""));
    let refresh = review::<RefreshGroup>(&[ID])
        .group(&current)
        .capacity(OTHER, 8);
    write(&refresh).rejects(&RefreshGroup::request(ID)?, ContractError::Intent);
    let _ = write(&refresh.effects(&[Replace])).exchange(
        RefreshGroup::request(ID)?,
        Method::Post,
        &format!("{path}/refresh"),
        Some("{}"),
        &body("refreshing", CPU, ""),
    );
    let delete = review::<DeleteGroup>(&[ID]).group(&current);
    write(&delete).rejects(&DeleteGroup::request(ID)?, ContractError::Intent);
    let _ = write(&delete.effects(&[Cascade])).exchange(
        DeleteGroup::request(ID)?,
        Method::Delete,
        &path,
        None,
        &body("deleting", CPU, ""),
    );
    Ok(())
}
