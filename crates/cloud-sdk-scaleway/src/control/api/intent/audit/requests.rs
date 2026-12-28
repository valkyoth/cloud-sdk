use super::*;

pub(in super::super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let name = action(spec)?;
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    if s.account().project().is_some() {
        let filter = match name {
            "ListEvents" | "ListCombinedEvents" | "GetLastEventsOverview" => "project_id",
            "GetImpactData" => "project_ids",
            _ => return Err(ContractError::Scope),
        };
        in_scope(s.get(filter).is_some())?;
    }
    for pair in s.fields {
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Text(value) if pair.field.name != "query" && pair.field.name != "description" => {
                bounded(value, 4096)?
            }
            Part::Array(items) => {
                count(items.len(), 128)?;
                for (i, p) in items.iter().enumerate() {
                    let text = p.text()?;
                    bounded(text, 256)?;
                    for old in items.iter().take(i) {
                        if old.text()? == text {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if spec.method == Method::Get {
        return match name {
            "ListEvents"
            | "ListAuthenticationEvents"
            | "ListSystemEvents"
            | "ListCombinedEvents" => events::filter(s),
            "GetTrail"
            | "ListProducts"
            | "GetLastEventsOverview"
            | "RetrieveAvailableFieldsForCustomAlertRules"
            | "GetCustomAlertRule"
            | "ListExportJobs"
            | "ListAlertRules"
            | "ListCustomAlertRules" => Ok(()),
            "GetImpactData" => footprint::filter(s, false),
            "GetImpactReportAvailability" => footprint::filter(s, true),
            _ => Err(ContractError::Route),
        };
    }
    let Approval::Audit(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    confirm(
        review.operation == spec.key
            && review.organization == org
            && review.locality == s.destination.locality(),
    )?;
    match (name, review.change) {
        ("UpdateTrail", AuditChange::Cockpit(project)) => {
            let cockpit = child(s, "cockpit")?;
            confirm(field(cockpit, "target_project_id")?.text()? == project.as_str())
        }
        ("DeleteExportJob", AuditChange::RemoveExport(target)) => {
            confirm(field(s, "export_job_id")?.text()? == target.as_str())
        }
        (
            "CreateExportJob",
            AuditChange::Export {
                bucket,
                region,
                project,
                prefix,
            },
        ) => {
            let target = child(s, "s3")?;
            confirm(
                field(target, "bucket")?.text()? == bucket.as_str()
                    && field(target, "region")?.text()? == region.as_str()
                    && optional(target, "prefix")? == prefix
                    && optional(target, "project_id")? == project.map(ProjectId::as_str),
            )?;
            if let Some(prefix) = prefix {
                check_prefix(prefix)?;
            }
            bounded(field(s, "name")?.text()?, 256)
        }
        ("DeleteCustomAlertRule" | "UpdateCustomAlertRule", AuditChange::Rule(target)) => {
            confirm(field(s, "custom_alert_rule_id")?.text()? == target.as_str())?;
            if spec.method == Method::Patch {
                valid(s.get("name").is_some() || s.get("description").is_some())?;
                metadata(s)?;
            }
            Ok(())
        }
        (
            "TestCustomAlertRule" | "CreateCustomAlertRule",
            AuditChange::Predicate(query, window, threshold),
        ) => {
            confirm(
                field(s, "query")?.text()? == query
                    && field(s, "evaluation_window")?.text()? == window
                    && field(s, "occurrences")?.integer()? == i128::from(threshold),
            )?;
            valid(
                !query.trim().is_empty()
                    && !query
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
            )?;
            count(query.len(), 16 * 1024)?;
            let duration = Duration::parse(window)?;
            valid((duration.seconds() > 0 || duration.nanos() > 0) && threshold > 0)?;
            if duration.seconds() > 604_800
                || (duration.seconds() == 604_800 && duration.nanos() != 0)
            {
                return Err(ContractError::Limit);
            }
            valid(optional(s, "severity")? != Some("unknown_severity"))?;
            metadata(s)
        }
        (
            "EnableAlertRules"
            | "DisableAlertRules"
            | "EnableCustomAlertRules"
            | "DisableCustomAlertRules"
            | "SetEnabledAlertRules"
            | "SetEnabledCustomAlertRules",
            change,
        ) => {
            let Part::Array(requested) = field(s, rule_ids(name)?)? else {
                return Err(ContractError::Value);
            };
            match change {
                AuditChange::DisableAll if name.starts_with("SetEnabled") => {
                    confirm(requested.is_empty())
                }
                AuditChange::Rules(selected) => {
                    confirm(!selected.is_empty() && requested.len() == selected.len())?;
                    for (id, choice) in requested.iter().zip(selected) {
                        confirm(id.text()? == choice.as_str())?;
                    }
                    Ok(())
                }
                _ => Err(ContractError::Intent),
            }
        }
        ("DownloadImpactReport", AuditChange::Report(date, report)) => {
            stamp(date)?;
            valid(matches!(report, "monthly" | "yearly"))?;
            confirm(field(s, "date")?.text()? == date && field(s, "type")?.text()? == report)
        }
        _ => Err(ContractError::Intent),
    }
}

fn metadata(s: Subject<'_>) -> Result<()> {
    if let Some(name) = optional(s, "name")? {
        bounded(name, 256)?;
    }
    if let Some(text) = optional(s, "description")? {
        count(text.len(), 4096)?;
        valid(!text.contains('\0'))?;
    }
    Ok(())
}

pub(super) fn check_prefix(value: &str) -> Result<()> {
    bounded(value, 1024)?;
    let prefix = value.strip_suffix('/').unwrap_or(value);
    valid(
        !prefix.contains(['\\', '?', '#', '%'])
            && prefix.split('/').all(|c| !matches!(c, "" | "." | "..")),
    )
}

pub(super) fn rule_ids(name: &str) -> Result<&'static str> {
    match name {
        "SetEnabledAlertRules" => Ok("enabled_alert_rule_ids"),
        "SetEnabledCustomAlertRules" => Ok("enabled_custom_alert_rule_ids"),
        "EnableAlertRules" | "DisableAlertRules" => Ok("alert_rule_ids"),
        "EnableCustomAlertRules" | "DisableCustomAlertRules" => Ok("custom_alert_rule_ids"),
        _ => Err(ContractError::Route),
    }
}
