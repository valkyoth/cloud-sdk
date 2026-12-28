use super::*;
use crate::wire::scalar::Timestamp;

pub(super) fn validate(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    let b = BodyFields(s.fields);
    match action {
        "ServerAction" | "ExportSnapshot" => return task(s, data.required("task")?),
        "PlanBlockMigration" => return disks::plan(s, data),
        "SetSecurityGroupRules" => {
            rules::outcomes(b, data)?;
            for item in data.required("rules")?.array()? {
                resources::identity(s, item, "rules")?;
            }
            return Ok(());
        }
        "UpdatePlacementGroupServers" | "SetPlacementGroupServers" => return membership(b, data),
        "UpdatePrivateNIC" => {
            matches_path(s, data, "id", "private_nic_id")?;
            return v1::resource(s, data, "private_nic");
        }
        "CreateSnapshot" => {
            if let Some(task_value) = data.get("task")? {
                task(s, task_value)?;
                if data.get("snapshot")?.is_none() {
                    return Ok(());
                }
            }
        }
        _ => {}
    }
    let (field, selector) = match action {
        "CreateIp" | "UpdateIp" => ("ip", None),
        "CreateImage" => ("image", None),
        "CreateSnapshot" => ("snapshot", None),
        "CreateVolume" => ("volume", None),
        "CreateSecurityGroup" => ("security_group", None),
        "CreateSecurityGroupRule" => ("rule", None),
        "CreatePlacementGroup" => ("placement_group", None),
        "CreatePrivateNIC" => ("private_nic", None),
        "CreateServer" => ("server", None),
        "SetImage" => ("image", Some("id")),
        "UpdateImage" => ("image", Some("image_id")),
        "SetVolume" => ("volume", Some("id")),
        "UpdateVolume" => ("volume", Some("volume_id")),
        "SetSecurityGroup" => ("security_group", Some("id")),
        "UpdateSecurityGroup" => ("security_group", Some("security_group_id")),
        "UpdateSecurityGroupRule" | "SetSecurityGroupRule" => {
            ("rule", Some("security_group_rule_id"))
        }
        "UpdatePlacementGroup" | "SetPlacementGroup" => {
            ("placement_group", Some("placement_group_id"))
        }
        "SetSnapshot" | "UpdateSnapshot" => ("snapshot", Some("snapshot_id")),
        "UpdateServer"
        | "AttachServerFileSystem"
        | "AttachServerVolume"
        | "DetachServerFileSystem"
        | "DetachServerVolume" => ("server", Some("server_id")),
        _ => return Err(ContractError::Route),
    };
    let item = data.required(field)?;
    if let Some(path) = selector {
        matches_path(s, item, "id", path)?;
    }
    v1::resource(s, item, field)?;
    if field == "rule" {
        rules::confirm(b, item, action == "UpdateSecurityGroupRule")?;
    }
    if let Some(input) = b.value("private_network_id") {
        echo(item.required("private_network_id")?, input)?;
    }
    if action == "CreateSnapshot"
        && let Some(base) = b.value("volume_id")
        && let Some(volume) = item.get("base_volume")?
    {
        echo(volume.required("id")?, base)?;
    }
    if let Some(Part::Bool(public)) = b.value("public")
        && item.required("public")?.boolean()? != *public
    {
        return Err(ContractError::Combination);
    }
    if action == "CreateIp" {
        echo(
            item.required("type")?,
            b.get("type").ok_or(ContractError::Missing)?,
        )?;
    }
    if let Some(Part::Bool(protected)) = b.value("protected")
        && item.required("protected")?.boolean()? != *protected
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn membership(b: BodyFields<'_>, data: &Value) -> Result<()> {
    let expected = b.array("servers")?;
    let actual = data.required("servers")?.array()?;
    if actual.len() != expected.len() {
        return Err(ContractError::Combination);
    }
    v1::members(data)?;
    for input in expected {
        if !actual
            .iter()
            .any(|entry| entry.required("id").is_ok_and(|v| echo(v, input).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn task(s: Subject<'_>, item: &Value) -> Result<()> {
    resources::identity(s, item, "tasks")?;
    item.required("status")?.with_text(name)??;
    if let Some(progress) = item.get("progress")?
        && !(0..=100).contains(&validation::signed(progress)?)
    {
        return Err(ContractError::Value);
    }
    if let (Some(start), Some(end)) = (
        optional(item, "started_at")?,
        optional(item, "terminated_at")?,
    ) && start.with_text(Timestamp::parse)?? > end.with_text(Timestamp::parse)??
    {
        return Err(ContractError::Combination);
    }
    // Never use href_from or href_result for a request or assume a terminal state.
    Ok(())
}
