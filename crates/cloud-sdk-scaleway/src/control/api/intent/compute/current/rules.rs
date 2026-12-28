use super::*;

pub(super) fn check(b: BodyFields<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    // Deleting a drop rule or changing group defaults can widen access.
    review.require(Effect::NetworkPolicy)?;
    match action {
        "DeleteSecurityGroupRules" if b.array("security_group_rule_ids")?.is_empty() => {
            Err(ContractError::Missing)
        }
        "UpdateSecurityGroupRule" => rule(b, true),
        "AddSecurityGroupRules" | "SetSecurityGroupRules" => {
            let entries = b.array("security_group_rules")?;
            if action == "AddSecurityGroupRules" && entries.is_empty() {
                return Err(ContractError::Missing);
            }
            for (i, entry) in entries.iter().enumerate() {
                let item = BodyFields::object(entry)?;
                rule(item, false)?;
                if let Some(position) = item.number("position")? {
                    for earlier in entries.iter().take(i) {
                        if BodyFields::object(earlier)?.number("position")? == Some(position) {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn rule(b: BodyFields<'_>, patch: bool) -> Result<()> {
    if !patch {
        for field in ["direction", "action", "protocol"] {
            b.require(field)?;
        }
    }
    if b.number("position")?.is_some_and(|n| n < 1) {
        return Err(ContractError::Value);
    }
    if let (Some(a), Some(z)) = (b.text("source_ip_range")?, b.text("destination_ip_range")?)
        && a.contains(':') != z.contains(':')
    {
        return Err(ContractError::Combination);
    }
    for field in ["source_ports", "destination_ports"] {
        if let Some(ports) = b.nested(field)? {
            if matches!(b.text("protocol")?, Some("any" | "icmp")) {
                return Err(ContractError::Combination);
            }
            let start = ports.number("start")?.ok_or(ContractError::Missing)?;
            let end = ports.number("end")?.ok_or(ContractError::Missing)?;
            network::range(Some(start), Some(end))?;
        }
    }
    Ok(())
}

pub(super) fn results(s: Subject<'_>, data: &Value, action: &str) -> Result<()> {
    let group = if action == "AddSecurityGroupRules" {
        data.required("security_group")?
    } else {
        data
    };
    alpha::resource(s, group, "security-groups")?;
    let b = BodyFields(s.fields);
    let members = group.required("rules")?.array()?;
    if members.len() > 512 {
        return Err(ContractError::Limit);
    }
    if action == "UpdateSecurityGroupRule" {
        let target = path(s, "security_group_rule_id")?;
        let current = member(members, target)?;
        for field in ["protocol", "direction", "action", "position"] {
            if let Some(expected) = b.value(field) {
                echo(current.required(field)?, expected)?;
            }
        }
        return Ok(());
    }
    equal(group.required("id")?, b.require("security_group_id")?)?;
    let rules = if action == "AddSecurityGroupRules" {
        data.required("added_rules")?.array()?
    } else {
        members
    };
    if rules.len() != b.array("security_group_rules")?.len() {
        return Err(ContractError::Combination);
    }
    for (i, rule) in rules.iter().enumerate() {
        network::rule(rule)?;
        rule.required("id")?.with_text(|observed| {
            id(observed)?;
            if action == "AddSecurityGroupRules" {
                let current = member(members, observed)?;
                for field in ["protocol", "direction", "action"] {
                    rule.required(field)?
                        .with_text(|v| equal(current.required(field)?, v))??;
                }
            }
            for other in rules.iter().take(i) {
                if other.required("id")?.with_text(|x| x == observed)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn member<'a>(members: &'a [Value], target: &str) -> Result<&'a Value> {
    let mut found = None;
    for rule in members {
        if rule.required("id")?.with_text(|v| v == target)? && found.replace(rule).is_some() {
            return Err(ContractError::Duplicate);
        }
    }
    found.ok_or(ContractError::Scope)
}
