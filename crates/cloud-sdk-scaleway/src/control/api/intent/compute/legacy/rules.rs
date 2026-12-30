use super::*;

pub(super) fn group(b: BodyFields<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    // Default policies, group deletion and even removing a deny rule can broaden
    // access. Intent does not try to derive a policy diff from a partial PATCH.
    review.require(Effect::NetworkPolicy)?;
    if b.has("enable_default_security")
        && (action != "SetSecurityGroup" || b.flag("enable_default_security") != review.smtp)
    {
        return Err(ContractError::Intent);
    }
    if action != "SetSecurityGroup" && b.has("organization_default") && b.has("project_default") {
        return Err(ContractError::Combination);
    }
    if b.has("servers") {
        for entry in b.array("servers")? {
            id(BodyFields::object(entry)?.require("id")?)?;
        }
    }
    Ok(())
}

pub(super) fn change(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    review.require(Effect::NetworkPolicy)?;
    match action {
        "DeleteSecurityGroupRule" => Ok(()),
        "SetSecurityGroupRules" => {
            let rules = b.array("rules")?;
            for (n, item) in rules.iter().enumerate() {
                let rule = BodyFields::object(item)?;
                for field in ["action", "direction", "protocol", "ip_range"] {
                    rule.require(field)?;
                }
                if rule.flag("editable") == Some(false) {
                    return Err(ContractError::Value);
                }
                let position = rule.number("position")?;
                if rules.len() > 1 && position.is_none() {
                    return Err(ContractError::Missing);
                }
                let expected = rule.text("id")?;
                for earlier in rules.iter().take(n) {
                    let before = BodyFields::object(earlier)?;
                    if before.number("position")? == position
                        || (expected.is_some() && before.text("id")? == expected)
                    {
                        return Err(ContractError::Duplicate);
                    }
                }
                ports(rule, false)?;
            }
            Ok(())
        }
        "SetSecurityGroupRule" => {
            if path(s, "security_group_rule_id")? != b.require("id")? {
                return Err(ContractError::Scope);
            }
            ports(b, false)
        }
        "CreateSecurityGroupRule" | "UpdateSecurityGroupRule" => {
            ports(b, action == "UpdateSecurityGroupRule")
        }
        _ => Err(ContractError::Route),
    }
}

fn ports(b: BodyFields<'_>, patch: bool) -> Result<()> {
    // PATCH uses zero to clear either port, unlike omission (leave unchanged).
    let from = b.number("dest_port_from")?.filter(|p| !patch || *p != 0);
    let to = b.number("dest_port_to")?.filter(|p| !patch || *p != 0);
    if matches!(b.text("protocol")?, Some("ICMP" | "ANY")) && (from.is_some() || to.is_some()) {
        return Err(ContractError::Combination);
    }
    if patch && !b.has("dest_port_from") {
        return network::range(to, None);
    }
    network::range(from, to)
}

pub(super) fn outcomes(b: BodyFields<'_>, data: &Value) -> Result<()> {
    let submitted = b.array("rules")?;
    let actual = data.required("rules")?.array()?;
    if actual.len() != submitted.len() {
        return Err(ContractError::Combination);
    }
    for (n, item) in actual.iter().enumerate() {
        let identity = item.required("id")?;
        for earlier in actual.iter().take(n) {
            if identity
                .with_text(|id| equal(earlier.required("id")?, id))?
                .is_ok()
            {
                return Err(ContractError::Duplicate);
            }
        }
        network::rule(item)?;
    }
    for entry in submitted {
        let rule = BodyFields::object(entry)?;
        let mut matched = false;
        for item in actual {
            if let Some(expected) = rule.text("id")?
                && equal(item.required("id")?, expected).is_err()
            {
                continue;
            }
            if let Some(position) = rule.get("position")
                && echo(item.required("position")?, position).is_err()
            {
                continue;
            }
            if matched {
                return Err(ContractError::Duplicate);
            }
            confirm(rule, item, false)?;
            matched = true;
        }
        if !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn confirm(b: BodyFields<'_>, item: &Value, patch: bool) -> Result<()> {
    if let Some(range) = b.text("ip_range")? {
        network::confirm_range(Some(range), item.required("ip_range")?)?;
    }
    for field in ["action", "direction", "protocol", "position"] {
        if let Some(input) = b.value(field) {
            echo(item.required(field)?, input)?;
        }
    }
    for field in ["dest_port_from", "dest_port_to"] {
        if !b.has(field) {
            continue;
        }
        let wanted = b.number(field)?.filter(|port| !patch || *port != 0);
        let got = optional(item, field)?
            .map(validation::unsigned)
            .transpose()?
            .map(i128::from);
        // A single port may be returned with its redundant upper bound elided.
        if wanted != got
            && !(field == "dest_port_to"
                && got.is_none()
                && wanted == b.number("dest_port_from")?)
        {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}
