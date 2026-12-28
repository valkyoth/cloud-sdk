use super::*;
use ContractError::{
    Combination, Duplicate, Intent as NoIntent, Limit, Missing, Route, Scope, Value,
};

#[test]
fn bounds_targets_nulls_and_step_arithmetic_are_checked() -> Result<()> {
    let approval = review::<CreateGroup>(&[])
        .effects(&[ManagedScaling, Replace])
        .capacity(OTHER, 8);
    let cpu = Cpu::object()?.with(Cpu::TARGET_AVG_PERCENT, 30)?;
    let memory = Memory::object()?.with(Memory::TARGET_AVG_PERCENT, 60)?;
    let fixed = Fixed::object()?.with(Fixed::SIZE, 9)?;
    let bounds = || {
        Policy::object()?
            .with(Policy::MINIMUM_SIZE, 2)?
            .with(Policy::MAXIMUM_SIZE, 8)
    };
    for (policy, error) in [
        (bounds()?, Missing),
        (bounds()?.with(Policy::FIXED_SIZE, &fixed)?, Combination),
        (
            bounds()?
                .with(Policy::CPU_TARGET, &cpu)?
                .with(Policy::MEMORY_TARGET, &memory)?,
            Combination,
        ),
        (bounds()?.with_null(Policy::CPU_TARGET)?, Missing),
        (
            bounds()?
                .with(Policy::CPU_TARGET, &cpu)?
                .with(Policy::SCALE_IN_STEP, 0)?,
            Combination,
        ),
        (
            bounds()?
                .with(Policy::CPU_TARGET, &cpu)?
                .with(Policy::SCALE_OUT_STEP, u32::MAX)?,
            Combination,
        ),
        (
            Policy::object()?
                .with(Policy::CPU_TARGET, &cpu)?
                .with(Policy::MINIMUM_SIZE, 4)?
                .with(Policy::MAXIMUM_SIZE, 2)?,
            Combination,
        ),
        (
            Policy::object()?
                .with(Policy::CPU_TARGET, &cpu)?
                .with(Policy::MINIMUM_SIZE, 4)?,
            Missing,
        ),
        (Policy::object()?.with(Policy::FIXED_SIZE, &fixed)?, Limit),
    ] {
        write(&approval).rejects(
            &CreateGroup::request(PROJECT, "workers", OTHER, &policy)?,
            error,
        );
    }
    for n in [0, 101, u32::MAX] {
        let target = Cpu::object()?.with(Cpu::TARGET_AVG_PERCENT, n)?;
        let policy = bounds()?.with(Policy::CPU_TARGET, &target)?;
        write(&approval).rejects(
            &CreateGroup::request(PROJECT, "workers", OTHER, &policy)?,
            Value,
        );
    }
    for duration in [
        "",
        "2.5",
        "P1D",
        "-0.1s",
        "-0s",
        "3.0000000001s",
        "315576000001s",
    ] {
        let policy = bounds()?
            .with(Policy::MEMORY_TARGET, &memory)?
            .with(Policy::SCALE_IN_COOLDOWN, duration)?;
        write(&approval).rejects(
            &CreateGroup::request(PROJECT, "workers", OTHER, &policy)?,
            Value,
        );
    }
    Ok(())
}

#[test]
fn reviewed_resource_and_live_group_must_agree() -> Result<()> {
    let current = read("active")?;
    let pending = read("scaling_out")?;
    let change = UpdateGroup::request(ID)?.with(UpdateGroup::NAME, "new")?;
    let evidence = review::<UpdateGroup>(&[ID]).capacity(OTHER, 8);
    write(&evidence).rejects(&change, NoIntent);
    write(&evidence.group(&pending)).rejects(&change, NoIntent);
    let approved = evidence.group(&current);
    write(&approved.capacity(OTHER, 7)).rejects(&change, Limit);
    write(&approved.capacity(ID, 8)).rejects(&change, Scope);
    write(
        &review::<DeleteGroup>(&[OTHER])
            .group(&current)
            .effects(&[Cascade]),
    )
    .rejects(&DeleteGroup::request(OTHER)?, Scope);
    write(&approved).rejects(&change.with(UpdateGroup::TEMPLATE_ID, ID)?, NoIntent);
    let policy = Policy::object()?.with(Policy::MINIMUM_SIZE, 9)?;
    write(&approved).rejects(
        &UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC, &policy)?,
        Combination,
    );
    let over = Policy::object()?.with(Policy::MAXIMUM_SIZE, 9)?;
    write(&approved).rejects(
        &UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC, &over)?,
        Limit,
    );
    Case {
        locality: Locality::Zonal(Zone::NlAms1),
        ..case()
    }
    .rejects(&GetGroup::request(ID)?, Route);
    case().rejects(&ListAlerts::request()?, Combination);
    case().rejects(
        &ListAlerts::request()?
            .with(ListAlerts::GROUP_ID, ID)?
            .with(ListAlerts::PROJECT_ID, PROJECT)?,
        Combination,
    );
    case().rejects(&ListGroups::request(OTHER)?, Scope);
    Ok(())
}

#[test]
fn backend_overlap_and_accidental_disablement_fail_closed() -> Result<()> {
    let evidence = review::<CreateGroup>(&[])
        .effects(&[ManagedScaling, NetworkPolicy, Replace])
        .capacity(OTHER, 8);
    let fixed = Fixed::object()?.with(Fixed::SIZE, 2)?;
    let policy = Policy::object()?.with(Policy::FIXED_SIZE, &fixed)?;
    let backend = Backend::object()?
        .with(Backend::BACKEND_ID, BACKEND)?
        .with(Backend::ADDRESS_FAMILY, "ipv6")?;
    let entries = [&backend, &backend];
    let load = || Balance::object()?.with(Balance::LOAD_BALANCER_ID, LB);
    for (config, reason) in [
        (load()?, Missing),
        (load()?.with(Balance::BACKENDS, &entries)?, Duplicate),
        (
            Balance::object()?.with(Balance::LOAD_BALANCER_ID, "")?,
            Combination,
        ),
    ] {
        let request = CreateGroup::request(PROJECT, "workers", OTHER, &policy)?
            .with(CreateGroup::LOAD_BALANCER_CONFIGURATION_SPEC, &config)?;
        write(&evidence).rejects(&request, reason);
    }
    Ok(())
}

#[test]
fn scoped_pages_do_not_accept_cross_membership_or_out_of_window_events() -> Result<()> {
    let cx = case();
    let alerts = ListAlerts::request()?.with(ListAlerts::GROUP_ID, ID)?;
    let path = format!("{API}/alerts?group_id={ID}");
    for entry in [
        format!(r#""group_id":"{OTHER}""#),
        format!(
            r#""group_id":"{ID}","opened_at":"2026-02-01T10:00:00Z","closed_at":"2026-02-01T09:00:00Z""#
        ),
    ] {
        cx.rejects_body(
            &alerts,
            &path,
            &format!(r#"{{"alerts":[{{{entry}}}],"total_count":1}}"#),
        );
    }
    let members = ListServers::request(ID)?;
    cx.rejects_body(
        &members,
        &format!("{API}/servers?group_id={ID}"),
        &format!(
            r#"{{"servers":[{{"server_id":"{OTHER}"}},{{"server_id":"{OTHER}"}}],"total_count":2}}"#
        ),
    );
    let logs = ListLogs::request(ID)?.with(ListLogs::START_TIME, "2026-01-01T00:00:00Z")?;
    Case {
        intent: Intent::default().sensitive().experimental(),
        ..cx
    }
    .rejects_body(
        &logs,
        &format!("{API}/logs?group_id={ID}&start_time=2026-01-01T00%3A00%3A00Z"),
        r#"{"logs":[{"timestamp":"2025-12-31T23:59:59Z","message":"old"}],"total_count":1}"#,
    );
    Ok(())
}

#[test]
fn group_identity_capacity_and_utc_boundaries_are_checked_after_decode() -> Result<()> {
    let request = GetGroup::request(ID)?;
    let path = format!("{API}/groups/{ID}");
    let valid = body("active", CPU, "");
    for invalid in [
        valid.replace(OTHER, "bogus"),
        valid.replace(PROJECT, OTHER),
        valid.replace(ID, OTHER),
        valid.replace("fr-par-1", "fr-par-2"),
        valid.replace("2026-03-31T23:59:59.75Z", "9999-12-31T23:59:59.75Z"),
        valid.replace("2.5s", "-1s"),
        valid.replace(r#""maximum_size":8"#, r#""maximum_size":1"#),
        valid.replace(r#""target_size":2"#, r#""target_size":9"#),
        valid.replace(r#""target_avg_percent":30"#, r#""target_avg_percent":101"#),
        valid.replace(
            r#""open_alerts":[]"#,
            &format!(r#""open_alerts":[{{"group_id":"{OTHER}"}}]"#),
        ),
        body("active", r#"{"minimum_size":2,"maximum_size":8}"#, ""),
    ] {
        case().rejects_body(&request, &path, &invalid);
    }
    Ok(())
}

#[test]
fn reducing_capacity_also_checks_steps_retained_by_patch() -> Result<()> {
    let policy = r#"{"minimum_size":2,"maximum_size":8,"scale_out_step":4,"cpu_target":{"target_avg_percent":30}}"#;
    let current = case().exchange(
        GetGroup::request(ID)?,
        Method::Get,
        &format!("{API}/groups/{ID}"),
        None,
        &body("active", policy, ""),
    );
    let approval = review::<UpdateGroup>(&[ID])
        .group(&current)
        .capacity(OTHER, 8);
    let narrow = Policy::object()?.with(Policy::MAXIMUM_SIZE, 4)?;
    write(&approval).rejects(
        &UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC, &narrow)?,
        Combination,
    );
    let adjusted = narrow.with(Policy::SCALE_OUT_STEP, 2)?;
    let _ = write(&approval).exchange(UpdateGroup::request(ID)?.with(UpdateGroup::SCALING_POLICY_SPEC,&adjusted)?,
        Method::Patch,&format!("{API}/groups/{ID}"),
        Some(r#"{"scaling_policy_spec":{"maximum_size":4,"scale_out_step":2}}"#),
        &body("active",r#"{"minimum_size":2,"maximum_size":4,"scale_out_step":2,"cpu_target":{"target_avg_percent":30}}"#,""));
    Ok(())
}
