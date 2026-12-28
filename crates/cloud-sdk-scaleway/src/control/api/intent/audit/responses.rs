use super::*;

pub(in super::super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let name = action(spec)?;
    match name {
        "ListEvents"
        | "ListAuthenticationEvents"
        | "ListSystemEvents"
        | "ListCombinedEvents"
        | "GetLastEventsOverview" => events::check(s, name, data),
        "GetImpactData" => footprint::data(s, data),
        "DownloadImpactReport" => footprint::report(data),
        "GetImpactReportAvailability" => footprint::availability(s, data),
        "TestCustomAlertRule" => {
            data.required("firing")?.boolean()?;
            Ok(())
        }
        "GetTrail" | "UpdateTrail" => trail(s, data),
        "ListExportJobs" => {
            let jobs = collection(data, "export_jobs", 100)?;
            unique(jobs, "id")?;
            for job in jobs {
                export(s, job, false)?;
            }
            Ok(())
        }
        "CreateExportJob" => export(s, data, true),
        "ListProducts" | "RetrieveAvailableFieldsForCustomAlertRules" => {
            let field = if name == "ListProducts" {
                "products"
            } else {
                "fields"
            };
            let rows = collection(data, field, 4096)?;
            in_scope(usize::try_from(data.required("total_count")?.unsigned()?) == Ok(rows.len()))?;
            for item in rows {
                item.required("name")?.with_text(|x| bounded(x, 512))??;
            }
            Ok(())
        }
        "ListAlertRules"
        | "ListCustomAlertRules"
        | "EnableAlertRules"
        | "EnableCustomAlertRules"
        | "DisableAlertRules"
        | "DisableCustomAlertRules"
        | "SetEnabledAlertRules"
        | "SetEnabledCustomAlertRules" => rules(s, name, data),
        "GetCustomAlertRule" | "CreateCustomAlertRule" | "UpdateCustomAlertRule" => {
            identity(s, data, "custom-alert-rules")?;
            if let Some(selected) = s.get("custom_alert_rule_id") {
                echo(data.required("id")?, selected)?;
            }
            for key in [
                "name",
                "description",
                "query",
                "evaluation_window",
                "severity",
                "occurrences",
            ] {
                if let Some(expected) = s.get(key) {
                    echo(data.required(key)?, expected)?;
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn identity(s: Subject<'_>, v: &Value, kind: &str) -> Result<()> {
    let key = v.required("id")?;
    key.with_text(id)??;
    equal(v.required("region")?, region(s)?.as_str())?;
    if let Some(srn) = present(v, "srn")? {
        srn.with_text(|name| {
            let srn = Srn::parse(name).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                cloud_sdk::service_id!("audit-trail"),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(key, srn.resource_id())
        })??;
    }
    Ok(())
}

fn trail(s: Subject<'_>, v: &Value) -> Result<()> {
    echo(v.required("organization_id")?, field(s, "organization_id")?)?;
    let returned = present(v, "cockpit")?;
    if let Some(cockpit) = returned {
        cockpit.required("target_project_id")?.with_text(id)??;
    }
    if s.get("cockpit").is_some() {
        echo(
            returned
                .ok_or(ContractError::Missing)?
                .required("target_project_id")?,
            field(child(s, "cockpit")?, "target_project_id")?,
        )?;
    }
    Ok(())
}

fn export(s: Subject<'_>, v: &Value, new: bool) -> Result<()> {
    identity(s, v, "export-jobs")?;
    echo(v.required("organization_id")?, field(s, "organization_id")?)?;
    let s3 = v.required("s3")?;
    valid(
        s3.required("bucket")?
            .with_text(|n| BucketName::new(n).is_ok())?,
    )?;
    valid(
        s3.required("region")?
            .with_text(|r| Region::parse(r).is_ok())?,
    )?;
    if let Some(p) = present(s3, "project_id")? {
        p.with_text(id)??;
    }
    if let Some(p) = present(s3, "prefix")? {
        p.with_text(requests::check_prefix)??;
    }
    if new {
        echo(v.required("name")?, field(s, "name")?)?;
        let expected = child(s, "s3")?;
        for key in ["bucket", "region", "prefix", "project_id"] {
            match (present(s3, key)?, expected.get(key)) {
                (Some(value), Some(selected)) => echo(value, selected)?,
                (None, None) => {}
                _ => return Err(ContractError::Scope),
            }
        }
    }
    Ok(())
}

fn rules(s: Subject<'_>, name: &str, data: &Value) -> Result<()> {
    let (key, kind) = if name.ends_with("CustomAlertRules") {
        ("custom_alert_rules", "custom-alert-rules")
    } else {
        ("alert_rules", "alert-rules")
    };
    let values = collection(data, key, 128)?;
    unique(values, "id")?;
    let requested = if name.starts_with("List") {
        None
    } else {
        let Part::Array(ids) = field(s, requests::rule_ids(name)?)? else {
            return Err(ContractError::Value);
        };
        in_scope(values.len() == ids.len())?;
        Some(ids)
    };
    for row in values {
        identity(s, row, kind)?;
        if let Some(ids) = requested {
            in_scope(
                row.required("id")?
                    .with_text(|id| ids.iter().any(|v| v.text() == Ok(id)))?,
            )?;
            let disabling = name.starts_with("Disable");
            in_scope(row.required("status")?.with_text(|v| {
                if disabling {
                    matches!(v, "disabled" | "disabling")
                } else {
                    matches!(v, "enabled" | "enabling")
                }
            })?)?;
        } else if let Some(status) = s.get("status") {
            echo(row.required("status")?, status)?;
        }
    }
    Ok(())
}
