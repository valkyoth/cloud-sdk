use super::*;

#[test]
fn route_creation_default_replacement_and_removal() -> Result<()> {
    let vpc = observed_vpc(&vpc())?;
    let create =
        || CreateRoute::request(VPC_ID, "10.8.0.0/16")?.with(CreateRoute::NEXTHOP_RESOURCE_ID, NIC);
    let _ = approve(VpcChange::CreateRoute(&create()?, &vpc, false)).exchange(
        create()?,
        Method::Post,
        &format!("{V}/routes"),
        Some(&format!(
            r#"{{"vpc_id":"{VPC_ID}","destination":"10.8.0.0/16","nexthop_resource_id":"{NIC}"}}"#
        )),
        &route(),
    );
    let path = format!("{V}/routes/{ROUTE}");
    let old = observed_route(&route())?;
    let update = || {
        UpdateRoute::request(ROUTE)?
            .with(UpdateRoute::DESTINATION, "0.0.0.0/0")?
            .with_null(UpdateRoute::NEXTHOP_RESOURCE_ID)?
            .with(UpdateRoute::NEXTHOP_VPC_CONNECTOR_ID, CONNECTOR)
    };
    let new = route()
        .replace("10.8.0.0/16", "0.0.0.0/0")
        .replace("null", &format!(r#""{CONNECTOR}""#))
        .replace(&format!(r#""{NIC}""#), "null");
    approve(VpcChange::UpdateRoute(&update()?, &vpc, &old, false))
        .rejects(&update()?, ContractError::Intent);
    let _ = approve(VpcChange::UpdateRoute(&update()?,&vpc,&old,true)).exchange(update()?, Method::Patch,&path,
        Some(&format!(r#"{{"destination":"0.0.0.0/0","nexthop_resource_id":null,"nexthop_vpc_connector_id":"{CONNECTOR}"}}"#)), &new);
    let current = observed_route(&new)?;
    let remove = DeleteRoute::request(ROUTE)?;
    approve(VpcChange::DeleteRoute(&remove, &vpc, &current, false))
        .rejects(&remove, ContractError::Intent);
    let _ = approve(VpcChange::DeleteRoute(&remove, &vpc, &current, true)).exchange(
        DeleteRoute::request(ROUTE)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn no_host_bits_unreviewed_target_or_read_only_route_change() -> Result<()> {
    let parent = observed_vpc(&vpc())?;
    let req =
        CreateRoute::request(VPC_ID, "10.8.0.7/16")?.with(CreateRoute::NEXTHOP_RESOURCE_ID, NIC)?;
    approve(VpcChange::CreateRoute(&req, &parent, false)).rejects(&req, ContractError::Value);
    let none = CreateRoute::request(VPC_ID, "10.8.0.0/16")?;
    approve(VpcChange::CreateRoute(&none, &parent, false))
        .rejects(&none, ContractError::Combination);
    let both = none
        .with(CreateRoute::NEXTHOP_RESOURCE_ID, NIC)?
        .with(CreateRoute::NEXTHOP_PRIVATE_NETWORK_ID, PN)?;
    approve(VpcChange::CreateRoute(&both, &parent, false))
        .rejects(&both, ContractError::Combination);
    let current = observed_route(&route())?;
    let clear = UpdateRoute::request(ROUTE)?.with_null(UpdateRoute::NEXTHOP_RESOURCE_ID)?;
    approve(VpcChange::UpdateRoute(&clear, &parent, &current, false))
        .rejects(&clear, ContractError::Combination);
    let remove = DeleteRoute::request(ROUTE)?;
    let protected = observed_route(&route().replace("false", "true"))?;
    approve(VpcChange::DeleteRoute(&remove, &parent, &protected, false))
        .rejects(&remove, ContractError::Intent);
    let unrelated = observed_route(&route().replace(VPC_ID, PEER))?;
    approve(VpcChange::DeleteRoute(&remove, &parent, &unrelated, false))
        .rejects(&remove, ContractError::Scope);
    Ok(())
}

#[test]
fn ingress_checks_effective_patch_against_observed_network() -> Result<()> {
    let parent = observed_network(&network().replace("10.0.0.0/24", "fd01::/64"))?;
    let create = || CreateIngressRule::request(VPC_ID, "fd00::/64", "fd01::1", PN);
    let _ = approve(VpcChange::CreateIngress(&create()?,&parent,false)).exchange(create()?, Method::Post,&format!("{V}/ingress-rules"),
        Some(&format!(r#"{{"vpc_id":"{VPC_ID}","source":"fd00::/64","nexthop_resource_ip":"fd01::1","nexthop_private_network_id":"{PN}"}}"#)),&ingress());
    let path = format!("{V}/ingress-rules/{RULE}");
    let old = cx().exchange(
        GetIngressRule::request(RULE)?,
        Method::Get,
        &path,
        None,
        &ingress(),
    );
    let edit = || {
        UpdateIngressRule::request(RULE)?
            .with(UpdateIngressRule::SOURCE, "::/0")?
            .with_null(UpdateIngressRule::DESCRIPTION)
    };
    approve(VpcChange::UpdateIngress(&edit()?, &old, &parent, false))
        .rejects(&edit()?, ContractError::Intent);
    let wrong = UpdateIngressRule::request(RULE)?
        .with(UpdateIngressRule::NEXTHOP_RESOURCE_IP, "10.0.0.7")?;
    approve(VpcChange::UpdateIngress(&wrong, &old, &parent, false))
        .rejects(&wrong, ContractError::Combination);
    let outside = UpdateIngressRule::request(RULE)?
        .with(UpdateIngressRule::NEXTHOP_RESOURCE_IP, "fd02::7")?;
    approve(VpcChange::UpdateIngress(&outside, &old, &parent, false))
        .rejects(&outside, ContractError::Scope);
    let _ = approve(VpcChange::UpdateIngress(&edit()?, &old, &parent, true)).exchange(
        edit()?,
        Method::Patch,
        &path,
        Some(r#"{"source":"::/0","description":null}"#),
        &ingress()
            .replace("fd00::/64", "::/0")
            .replace(r#""source""#, r#""description":null,"source""#),
    );
    let _ = approve(VpcChange::DeleteIngress(&DeleteIngressRule::request(RULE)?)).exchange(
        DeleteIngressRule::request(RULE)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

fn acl_rule(port: u32, action: &str) -> Result<Record<'_, AclRuleInput>> {
    AclRuleInput::object(AclRuleInputFields {
        protocol: "TCP",
        source: "10.0.0.7/24",
        src_port_low: 0,
        src_port_high: 65535,
        destination: "10.1.0.0/16",
        dst_port_low: 443,
        dst_port_high: port,
        action,
        description: "web",
    })
}

#[test]
fn acl_replacement_binds_rule_order_policy_and_accept_effects() -> Result<()> {
    let allow = acl_rule(443, "accept")?;
    let drop = acl_rule(443, "drop")?;
    let rules = [&allow];
    let request = || SetAcl::request(VPC_ID, &rules, false, "drop");
    let reviewed = request()?;
    let case = approve(VpcChange::ReplaceAcl(&reviewed, false, true));
    approve(VpcChange::ReplaceAcl(&reviewed, false, false))
        .rejects(&reviewed, ContractError::Intent);
    case.rejects(
        &SetAcl::request(VPC_ID, &rules, false, "accept")?,
        ContractError::Intent,
    );
    let order = [&drop, &allow];
    let desired = SetAcl::request(VPC_ID, &order, false, "drop")?;
    approve(VpcChange::ReplaceAcl(&desired, false, true)).rejects(
        &SetAcl::request(VPC_ID, &[&allow, &drop], false, "drop")?,
        ContractError::Intent,
    );
    let _ = case.exchange(request()?, Method::Put,&format!("{V}/vpcs/{VPC_ID}/acl-rules"),
        Some(r#"{"rules":[{"protocol":"TCP","source":"10.0.0.7/24","src_port_low":0,"src_port_high":65535,"destination":"10.1.0.0/16","dst_port_low":443,"dst_port_high":443,"action":"accept","description":"web"}],"is_ipv6":false,"default_policy":"drop"}"#),ACL);
    let v6 = SetAcl::request(VPC_ID, &rules, true, "drop")?;
    approve(VpcChange::ReplaceAcl(&v6, false, true)).rejects(&v6, ContractError::Combination);
    let wider = SetAcl::request(VPC_ID, &[], false, "accept")?;
    approve(VpcChange::ReplaceAcl(&wider, false, false)).rejects(&wider, ContractError::Intent);
    for port in [442, 65536] {
        let invalid = acl_rule(port, "drop")?;
        let values = [&invalid];
        let req = SetAcl::request(VPC_ID, &values, false, "drop")?;
        approve(VpcChange::ReplaceAcl(&req, false, false)).rejects(&req, ContractError::Value);
    }
    Ok(())
}

#[test]
fn required_nullable_rule_description_is_never_omitted() -> Result<()> {
    let rule =
        AclRuleInput::without_description("ANY", "::/0", (0, 0), "fd00::/64", (0, 0), "drop")?;
    let rules = [&rule];
    let request = SetAcl::request(VPC_ID, &rules, true, "accept")?;
    let _ = approve(VpcChange::ReplaceAcl(&request, true,false)).exchange(
        SetAcl::request(VPC_ID,&rules,true,"accept")?, Method::Put,&format!("{V}/vpcs/{VPC_ID}/acl-rules"),
        Some(r#"{"rules":[{"protocol":"ANY","source":"::/0","src_port_low":0,"src_port_high":0,"destination":"fd00::/64","dst_port_low":0,"dst_port_high":0,"action":"drop","description":null}],"is_ipv6":true,"default_policy":"accept"}"#),
        r#"{"rules":[{"protocol":"ANY","source":"::/0","src_port_low":0,"src_port_high":0,"destination":"fd00::/64","dst_port_low":0,"dst_port_high":0,"action":"drop","description":null}],"default_policy":"accept"}"#);
    Ok(())
}

#[test]
fn rule_limit_precedes_snapshot_allocation_and_no_extra_field_is_approved() -> Result<()> {
    let rule = acl_rule(443, "drop")?;
    let rules = alloc::vec![&rule; 1025];
    let request = SetAcl::request(VPC_ID, &rules, false, "drop")?;
    approve(VpcChange::ReplaceAcl(&request, false, false)).rejects(&request, ContractError::Limit);
    let req = UpdateVPC::request(VPC_ID)?.with(UpdateVPC::NAME, "next")?;
    let extra = UpdateVPC::request(VPC_ID)?
        .with(UpdateVPC::NAME, "next")?
        .with_null(UpdateVPC::TAGS)?;
    approve(VpcChange::UpdateVpc(&req)).rejects(&extra, ContractError::Intent);
    let clear = UpdateVPC::request(VPC_ID)?
        .with(UpdateVPC::NAME, "next")?
        .with(UpdateVPC::TAGS, &[])?;
    approve(VpcChange::UpdateVpc(&extra)).rejects(&clear, ContractError::Intent);
    Ok(())
}
