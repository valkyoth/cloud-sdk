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
    let add = review::<AddSecurityGroupRules>(&[]).effects(&[NetworkPolicy]);
    let _ = write(&add).exchange(
        AddSecurityGroupRules::request(ID, &rules)?,
        Method::Post,
        &path,
        Some(&request),
        &format!(r#"{{"security_group":{group},"added_rules":{applied}}}"#),
    );
    for malformed in [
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
