use super::*;

fn state(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    regional(s, v)?;
    srn(
        s,
        v,
        "alert-manager",
        v.required("project_id")?,
        Some(("projects", project(s)?)),
    )?;
    let enabled = v.required("alert_manager_enabled")?.boolean()?;
    let managed = v.required("managed_alerts_enabled")?.boolean()?;
    valid(!managed || enabled)?;
    let url = optional(v, "alert_manager_url")?;
    if let Some(raw) = url {
        raw.with_text(|x| {
            urls::source(x, region(s)?, CockpitKind::AlertManager, None, project(s)?)
        })??;
    } else if enabled {
        return Err(ContractError::Missing);
    }
    match a {
        Inspect => Ok(()),
        EnableManager(_) => same(enabled && !managed),
        DisableAndClear(_) => same(!enabled && !managed),
        Managed(old, expected) => {
            same(enabled && expected == managed)?;
            old.get(Manager::ALERT_MANAGER_URL)?
                .required()?
                .inspect(|x| equal(url.ok_or(ContractError::Missing)?, x))?
        }
        _ => Err(ContractError::Intent),
    }
}

fn point(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    regional(s, v)?;
    let to = v.required("email")?.required("to")?;
    to.with_text(email)??;
    let actual = v.required("send_resolved_notifications")?.boolean()?;
    if let Contact(_, addr, resolved) = a {
        equal(to, addr)?;
        same(actual == resolved)?;
    }
    Ok(())
}

fn contacts(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    v.required("has_additional_receivers")?.boolean()?;
    v.required("has_additional_contact_points")?.boolean()?;
    let rows = v.required("contact_points")?.array()?;
    bound(rows.len(), 100)?;
    for (i, p) in rows.iter().enumerate() {
        point(s, p, a)?;
        p.required("email")?.required("to")?.with_text(|x| {
            for old in rows.iter().take(i) {
                if old
                    .required("email")?
                    .required("to")?
                    .with_text(|o| o.eq_ignore_ascii_case(x))?
                {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn changed(v: &Value, key: &str, a: Action<'_>) -> Result<()> {
    let Rules(selection) = a else {
        return Err(ContractError::Intent);
    };
    each(v, key, "", 512, |x| {
        x.with_text(|id| {
            uuid(id)?;
            if let super::super::Rules::Selected(approved) = selection {
                same(approved.iter().any(|e| e.as_str() == id))?;
            }
            Ok(())
        })?
    })
}

fn counts(s: Subject<'_>, v: &Value) -> Result<()> {
    let mut total = 0u64;
    let expected = get_num(v, "preconfigured_rules_count")?
        .checked_add(get_num(v, "custom_rules_count")?)
        .ok_or(ContractError::Limit)?;
    each(
        v,
        "rules_count_by_datasource",
        "data_source_id",
        512,
        |row| {
            scope(s, row)?;
            row.required("data_source_id")?.with_text(uuid)??;
            check_text(row, "data_source_name", 255)?;
            total = total
                .checked_add(get_num(row, "rules_count")?)
                .ok_or(ContractError::Limit)?;
            Ok(())
        },
    )?;
    same(total == expected)
}

// Bounded Prometheus duration spelling, not a protobuf duration or an expression.
fn duration(mut raw: &str) -> Result<()> {
    label(raw, 64)?;
    if raw == "0" {
        return Ok(());
    }
    let mut previous = 0;
    while !raw.is_empty() {
        let n = raw.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, remaining) = raw.split_at(n);
        valid(digits.parse::<u64>().is_ok())?;
        let (ordinal, suffix) = ["y", "w", "d", "h", "ms", "m", "s"]
            .iter()
            .find_map(|unit| {
                let ordinal = match *unit {
                    "y" => 1,
                    "w" => 2,
                    "d" => 3,
                    "h" => 4,
                    "m" => 5,
                    "s" => 6,
                    _ => 7,
                };
                remaining.strip_prefix(unit).map(|tail| (ordinal, tail))
            })
            .ok_or(ContractError::Value)?;
        valid(previous < ordinal)?;
        previous = ordinal;
        raw = suffix;
    }
    Ok(())
}

fn alert(s: Subject<'_>, v: &Value, source: &View<'_, Source>) -> Result<()> {
    regional(s, v)?;
    source
        .get(Source::ID)?
        .required()?
        .inspect(|id| equal(v.required("data_source_id")?, id))??;
    let fixed = v.required("preconfigured")?.boolean()?;
    if s.get("is_preconfigured").is_some() {
        same(flag(s, "is_preconfigured")? == fixed)?;
    }
    echo_input(s, v, "rule_status")?;
    echo_input(s, v, "state")?;
    valid(v.required("rule_status")?.with_text(|k| {
        k == "enabled" || fixed && matches!(k, "enabling" | "disabling" | "disabled")
    })?)?;
    valid(
        v.required("state")?
            .with_text(|k| matches!(k, "pending" | "firing" | "inactive"))?,
    )?;
    check_text(v, "name", 255)?;
    v.required("rule")?.with_text(|rule| {
        bound(rule.len(), 16_384)?;
        valid(!rule.trim().is_empty() && !rule.contains('\0'))
    })??;
    v.required("duration")?.with_text(duration)??;
    let info = optional(v, "preconfigured_data")?;
    valid(fixed == info.is_some())?;
    if let Some(meta) = info {
        meta.required("preconfigured_rule_id")?.with_text(uuid)??;
        for key in ["display_name", "product_name", "product_family"] {
            check_text(meta, key, 255)?;
        }
        if let Some(desc) = meta.get("display_description")? {
            desc.with_text(|x| bound(x.len(), 4096))??;
        }
    }
    if let Some(map) = v.get("annotations")? {
        let mut count = 0usize;
        output::visit(map, |key, value| {
            count = count.saturating_add(1);
            bound(count, 64)?;
            label(key, 255)?;
            value.with_text(|x| bound(x.len(), 4096))?
        })?;
    }
    Ok(())
}

pub(in super::super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    match op {
        "GetAlertManager"
        | "EnableAlertManager"
        | "DisableAlertManager"
        | "EnableManagedAlerts"
        | "DisableManagedAlerts" => state(s, v, a),
        "CreateContactPoint" | "UpdateContactPoint" => point(s, v, a),
        "ListContactPoints" => contacts(s, v, a),
        "EnableAlertRules" => changed(v, "enabled_rule_ids", a),
        "DisableAlertRules" => changed(v, "disabled_rule_ids", a),
        "GetRulesCount" => counts(s, v),
        "ListAlerts" => {
            let Alerts(source) = a else {
                return Err(ContractError::Intent);
            };
            let seq = v.required("alerts")?.array()?;
            bound(seq.len(), 1024)?;
            same(u64::try_from(seq.len()).ok() == Some(get_num(v, "total_count")?))?;
            for row in seq {
                alert(s, row, source)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}
