use super::*;
use ComputeEffect::*;
use alpha::*;

#[test]
fn dedicated_pool_is_organization_scoped_but_placement_belongs_to_project() -> Result<()> {
    let _ = write(&review::<UpdateDedicatedPool>(&[ID])).exchange(
        UpdateDedicatedPool::request(ID)?.with(UpdateDedicatedPool::NAME, "shared")?,
        Method::Patch,
        &format!("{ALPHA}/dedicated-pools/{ID}"),
        Some(r#"{"name":"shared"}"#),
        &format!(r#"{{"id":"{ID}","organization_id":"{ORG}","name":"shared","zone":"fr-par-1"}}"#),
    );
    let path = format!("{ALPHA}/placement-groups");
    let group = format!(
        r#"{{{},"name":"spread","policy_type":"max_availability"}}"#,
        zonal()
    );
    let _ = write(&review::<CreatePlacementGroup>(&[])).exchange(
        CreatePlacementGroup::request(PROJECT, "spread", "max_availability")?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"spread","policy_type":"max_availability"}}"#
        )),
        &group,
    );
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdatePlacementGroup>(&[ID])).exchange(
        UpdatePlacementGroup::request(ID)?.with(UpdatePlacementGroup::TAGS, &["env:test"])?,
        Method::Patch,
        &path,
        Some(r#"{"tags":["env:test"]}"#),
        &group,
    );
    let _ = write(&review::<DeletePlacementGroup>(&[ID])).exchange(
        DeletePlacementGroup::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn interfaces_distinguish_unattached_deletion_and_detach_then_delete() -> Result<()> {
    let path = format!("{ALPHA}/private-network-interfaces");
    let nic = format!(
        r#"{{{},"private_network_id":"{OTHER}","mac_address":"02:00:00:00:00:01"}}"#,
        zonal()
    );
    let _ = write(&review::<CreatePrivateNetworkInterface>(&[])).exchange(
        CreatePrivateNetworkInterface::request(OTHER, PROJECT)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"private_network_id":"{OTHER}","project_id":"{PROJECT}"}}"#
        )),
        &nic,
    );
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdatePrivateNetworkInterface>(&[ID]).effects(&[NetworkPolicy]))
        .exchange(
            UpdatePrivateNetworkInterface::request(ID)?
                .with(UpdatePrivateNetworkInterface::SECURITY_GROUP_ID, OTHER)?,
            Method::Patch,
            &path,
            Some(&format!(r#"{{"security_group_id":"{OTHER}"}}"#)),
            &nic,
        );
    let delete = DeletePrivateNetworkInterface::request(ID)?;
    let remove = review::<DeletePrivateNetworkInterface>(&[ID]);
    write(&remove.attachment(ID, Some(OTHER))).rejects(&delete, ContractError::Intent);
    let _ = write(&remove.attachment(ID, None)).exchange(delete, Method::Delete, &path, None, "");
    let cascade = review::<DetachAndDeletePrivateNetworkInterface>(&[ID])
        .attachment(ID, Some(OTHER))
        .effects(&[Cascade]);
    let _ = write(&cascade).exchange(
        DetachAndDeletePrivateNetworkInterface::request(ID)?,
        Method::Post,
        &format!("{path}/detach-and-delete"),
        Some("{}"),
        &nic,
    );
    Ok(())
}

#[test]
fn stateless_and_disable_default_rules_are_not_v1_positive_flags() -> Result<()> {
    let create = CreateSecurityGroup::request(CreateSecurityGroupFields {
        name: "locked",
        description: "no ingress",
        disable_default_rules: false,
        project_id: PROJECT,
        project_default: false,
        inbound_default_action: "drop",
        outbound_default_action: "accept",
        stateless: false,
    })?;
    let path = format!("{ALPHA}/security-groups");
    let group = format!(r#"{{{},"name":"locked","rules":[]}}"#, zonal());
    let _ = write(&review::<CreateSecurityGroup>(&[]).effects(&[NetworkPolicy])).exchange(
        create, Method::Post, &path, Some(&format!(concat!(
            r#"{{"name":"locked","description":"no ingress","disable_default_rules":false,"project_id":"{}","#,
            r#""project_default":false,"inbound_default_action":"drop","outbound_default_action":"accept","stateless":false}}"#),PROJECT)), &group);
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdateSecurityGroup>(&[ID]).effects(&[NetworkPolicy])).exchange(
        UpdateSecurityGroup::request(ID)?
            .with(UpdateSecurityGroup::OUTBOUND_DEFAULT_ACTION, "drop")?,
        Method::Patch,
        &path,
        Some(r#"{"outbound_default_action":"drop"}"#),
        &group,
    );
    let _ = write(&review::<DeleteSecurityGroup>(&[ID]).effects(&[NetworkPolicy])).exchange(
        DeleteSecurityGroup::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn lowercase_protocol_nested_ports_and_rule_membership() -> Result<()> {
    use SecurityGroupRuleConfig as Rule;
    use SecurityGroupRulePortRangeInput as Ports;

    let path = format!("{ALPHA}/security-group-rules");
    let ports = Ports::object()?
        .with(Ports::START, 443)?
        .with(Ports::END, 443)?;
    let rule = Rule::object()?
        .with(Rule::PROTOCOL, "tcp")?
        .with(Rule::DIRECTION, "inbound")?
        .with(Rule::ACTION, "accept")?
        .with(Rule::SOURCE_IP_RANGE, "192.0.2.0/24")?
        .with(Rule::DESTINATION_PORTS, &ports)?
        .with(Rule::POSITION, 1)?;
    let rules = [&rule];
    let expected = concat!(
        r#""protocol":"tcp","direction":"inbound","action":"accept","source_ip_range":"192.0.2.0/24","#,
        r#""destination_ports":{"start":443,"end":443},"position":1"#
    );
    let request =
        format!(r#"{{"security_group_id":"{ID}","security_group_rules":[{{{expected}}}]}}"#);
    let applied = format!(r#"[{{"id":"{OTHER}",{expected}}}]"#);
    let group = format!(r#"{{{},"rules":{applied}}}"#, zonal());
    let _ = case().exchange(
        GetSecurityGroup::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/security-groups/{ID}"),
        None,
        &group.replace("192.0.2.0/24", "192.0.2.9/24"),
    );
    let add = review::<AddSecurityGroupRules>(&[]).effects(&[NetworkPolicy]);
    let normalized = applied.replace(
        r#""position":1"#,
        r#""position":1,"destination_ip_range":"0.0.0.0/0""#,
    );
    let _ = write(&add).exchange(
        AddSecurityGroupRules::request(ID, &rules)?,
        Method::Post,
        &path,
        Some(&request),
        &format!(r#"{{"security_group":{group},"added_rules":{normalized}}}"#),
    );
    let _ = write(&add).exchange(
        AddSecurityGroupRules::request(ID, &rules)?,
        Method::Post,
        &path,
        Some(&request),
        &format!(r#"{{"security_group":{group},"added_rules":{applied}}}"#),
    );
    for malformed in [
        format!(r#"{{"security_group":{group},"added_rules":{normalized}}}"#)
            .replace("0.0.0.0/0", "0.0.0.0/1"),
        format!(r#"{{"security_group":{group},"added_rules":{normalized}}}"#)
            .replace("0.0.0.0/0", "::/0"),
        format!(r#"{{"security_group":{group},"added_rules":{applied}}}"#)
            .replace("accept", "drop"),
        format!(r#"{{"security_group":{group},"added_rules":{applied}}}"#)
            .replace("192.0.2.0/24", "0.0.0.0/0"),
        format!(
            r#"{{"security_group":{},"added_rules":{applied}}}"#,
            group.replace("443", "444")
        ),
        format!(
            r#"{{"security_group":{},"added_rules":{applied}}}"#,
            group.replace("192.0.2.0/24", "0.0.0.0/0")
        ),
        format!(r#"{{"security_group":{group},"added_rules":[]}}"#),
        format!(r#"{{"security_group":{group},"added_rules":[{{}}]}}"#),
        format!(
            r#"{{"security_group":{group},"added_rules":{}}}"#,
            applied.replace(OTHER, ID)
        ),
        format!(
            r#"{{"security_group":{group},"added_rules":{}}}"#,
            applied.replace("accept", "drop")
        ),
        format!(
            r#"{{"security_group":{},"added_rules":{applied}}}"#,
            group.replace(ID, OTHER)
        ),
    ] {
        write(&add).malformed(
            AddSecurityGroupRules::request(ID, &rules)?,
            Method::Post,
            &path,
            &request,
            &malformed,
        )?;
    }
    let set = SetSecurityGroupRules::request(ID, &rules)?;
    let decision = review::<SetSecurityGroupRules>(&[]).effects(&[NetworkPolicy]);
    write(&decision).rejects(&set, ContractError::Intent);
    for changed in [
        group.replace("accept", "drop"),
        group.replace("inbound", "outbound"),
        group.replace("tcp", "udp"),
        group.replace("192.0.2.0/24", "0.0.0.0/0"),
        group.replace(r#""end":443"#, r#""end":444"#),
        group.replace(r#""position":1"#, r#""position":2"#),
    ] {
        write(&decision.effects(&[NetworkPolicy, Replace])).malformed(
            SetSecurityGroupRules::request(ID, &rules)?,
            Method::Put,
            &path,
            &request,
            &changed,
        )?;
    }
    let _ = write(&decision.effects(&[NetworkPolicy, Replace])).exchange(
        set,
        Method::Put,
        &path,
        Some(&request),
        &group,
    );
    let _ = write(&review::<UpdateSecurityGroupRule>(&[OTHER]).effects(&[NetworkPolicy])).exchange(
        UpdateSecurityGroupRule::request(OTHER)?.with(UpdateSecurityGroupRule::POSITION, 1)?,
        Method::Patch,
        &format!("{path}/{OTHER}"),
        Some(r#"{"position":1}"#),
        &group,
    );
    let _ = write(&review::<DeleteSecurityGroupRules>(&[]).effects(&[NetworkPolicy])).exchange(
        DeleteSecurityGroupRules::request(&[OTHER])?,
        Method::Delete,
        &path,
        Some(&format!(r#"{{"security_group_rule_ids":["{OTHER}"]}}"#)),
        "",
    );
    Ok(())
}

#[test]
fn returned_rules_are_matched_once_regardless_of_order() -> Result<()> {
    use SecurityGroupRuleConfig as Rule;
    let rule = || {
        Rule::object()?
            .with(Rule::PROTOCOL, "tcp")?
            .with(Rule::DIRECTION, "inbound")
    };
    let drop = rule()?.with(Rule::ACTION, "drop")?;
    let accept = rule()?.with(Rule::ACTION, "accept")?;
    let entries = [&drop, &accept];
    let request = || SetSecurityGroupRules::request(ID, &entries);
    let policy = r#""protocol":"tcp","direction":"inbound""#;
    let payload = format!(
        r#"{{"security_group_id":"{ID}","security_group_rules":[{{{policy},"action":"drop"}},{{{policy},"action":"accept"}}]}}"#
    );
    let group = format!(
        r#"{{{},"rules":[{{"id":"{OTHER}",{policy},"action":"accept","position":2}},{{"id":"{ID}",{policy},"action":"drop","position":1}}]}}"#,
        zonal()
    );
    let path = format!("{ALPHA}/security-group-rules");
    let review = review::<SetSecurityGroupRules>(&[]).effects(&[NetworkPolicy, Replace]);
    let _ = write(&review).exchange(request()?, Method::Put, &path, Some(&payload), &group);
    // Both actions are identical; only the second rule requires IPv6.
    let v6 = rule()?
        .with(Rule::ACTION, "drop")?
        .with(Rule::SOURCE_IP_RANGE, "::/0")?;
    let pair = [&drop, &v6];
    let wire = payload.replace(
        r#""action":"accept""#,
        r#""action":"drop","source_ip_range":"::/0""#,
    );
    let observed = group
        .replace(
            r#""action":"drop""#,
            r#""action":"drop","source_ip_range":"0.0.0.0/0""#,
        )
        .replace(
            r#""action":"accept""#,
            r#""action":"drop","source_ip_range":"::/0""#,
        );
    let _ = write(&review).exchange(
        SetSecurityGroupRules::request(ID, &pair)?,
        Method::Put,
        &path,
        Some(&wire),
        &observed,
    );
    write(&review).malformed(
        SetSecurityGroupRules::request(ID, &pair)?,
        Method::Put,
        &path,
        &wire,
        &observed.replace("::/0", "0.0.0.0/0"),
    )?;
    // Both replies contain the source range, but only the first has a destination.
    let dest = rule()?
        .with(Rule::ACTION, "drop")?
        .with(Rule::DESTINATION_IP_RANGE, "::/0")?;
    let source_field = r#""source_ip_range":"::/0""#;
    let dest_field = r#""destination_ip_range":"::/0""#;
    let wire = format!(
        r#"{{"security_group_id":"{ID}","security_group_rules":[{{{policy},"action":"drop",{source_field}}},{{{policy},"action":"drop",{dest_field}}}]}}"#
    );
    let observed = observed.replace("0.0.0.0/0", "::/0").replacen(
        source_field,
        &format!("{source_field},{dest_field}"),
        1,
    );
    let _ = write(&review).exchange(
        SetSecurityGroupRules::request(ID, &[&v6, &dest])?,
        Method::Put,
        &path,
        Some(&wire),
        &observed,
    );
    write(&review).malformed(
        SetSecurityGroupRules::request(ID, &[&v6, &dest])?,
        Method::Put,
        &path,
        &wire,
        &observed.replace(&format!(",{dest_field}"), ""),
    )?;
    write(&review).malformed(
        request()?,
        Method::Put,
        &path,
        &payload,
        &group.replace("drop", "accept"),
    )?;
    Ok(())
}

#[test]
fn update_checks_both_ranges_and_port_bounds_and_distinguishes_clear() -> Result<()> {
    use SecurityGroupRulePortRangeInput as Ports;
    use UpdateSecurityGroupRule as Update;
    let review = review::<Update>(&[OTHER]).effects(&[NetworkPolicy, Replace]);
    let path = format!("{ALPHA}/security-group-rules/{OTHER}");
    for cidr in ["10.0.0.1/0", "2001:db8::1/64"] {
        write(&review).rejects(
            &Update::request(OTHER)?.with(Update::DESTINATION_IP_RANGE, cidr)?,
            ContractError::Value,
        );
    }
    let ports = Ports::object()?
        .with(Ports::START, 100)?
        .with(Ports::END, 200)?;
    let patch = || {
        Update::request(OTHER)?
            .with(Update::SOURCE_IP_RANGE, "192.0.2.0/24")?
            .with(Update::DESTINATION_IP_RANGE, "198.51.100.0/24")?
            .with(Update::SOURCE_PORTS, &ports)?
            .with(Update::DESTINATION_PORTS, &ports)
    };
    let fields = concat!(
        r#""source_ip_range":"192.0.2.0/24","destination_ip_range":"198.51.100.0/24","#,
        r#""source_ports":{"start":100,"end":200},"destination_ports":{"start":100,"end":200}"#
    );
    let payload = format!("{{{fields}}}");
    let group = format!(
        r#"{{{},"rules":[{{"id":"{OTHER}","protocol":"tcp",{fields}}}]}}"#,
        zonal()
    );
    let _ = write(&review).exchange(patch()?, Method::Patch, &path, Some(&payload), &group);
    for bad in [
        group.replace("192.0.2.0/24", "0.0.0.0/0"),
        group.replace("198.51.100.0/24", "0.0.0.0/0"),
        group.replacen(r#""start":100"#, r#""start":101"#, 1),
        group.replace(
            r#""destination_ports":{"start":100,"end":200}"#,
            r#""destination_ports":{"start":100,"end":201}"#,
        ),
    ] {
        write(&review).malformed(patch()?, Method::Patch, &path, &payload, &bad)?;
    }
    let clear = || Update::request(OTHER)?.with_null(Update::SOURCE_IP_RANGE);
    let payload = r#"{"source_ip_range":null}"#;
    write(&review).malformed(clear()?, Method::Patch, &path, payload, &group)?;
    let cleared = group.replace(r#""source_ip_range":"192.0.2.0/24","#, "");
    let _ = write(&review).exchange(clear()?, Method::Patch, &path, Some(payload), &cleared);
    let any = group.replace("192.0.2.0/24", "0.0.0.0/0");
    let _ = write(&review).exchange(clear()?, Method::Patch, &path, Some(payload), &any);
    let v6 = || Update::request(OTHER)?.with(Update::DESTINATION_IP_RANGE, "2001:DB8:0::/48");
    let payload = r#"{"destination_ip_range":"2001:DB8:0::/48"}"#;
    let observed = cleared.replace("198.51.100.0/24", "2001:db8::/48");
    let _ = write(&review).exchange(v6()?, Method::Patch, &path, Some(payload), &observed);
    for changed in ["2001:db8::/49", "2001:db8:1::/48", "2001:db8::1/48", "::/0"] {
        write(&review).malformed(
            v6()?,
            Method::Patch,
            &path,
            payload,
            &observed.replace("2001:db8::/48", changed),
        )?;
    }
    Ok(())
}
