use super::*;
use ComputeEffect::*;
use v1::*;

#[test]
fn security_group_replacement_binds_read_only_smtp_and_default_policies() -> Result<()> {
    let path = format!("{INSTANCE}/security_groups");
    let group = format!(r#"{{"security_group":{{{}}}}}"#, owned());
    write(&review::<CreateSecurityGroup>(&[]).effects(&[NetworkPolicy])).created(
        CreateSecurityGroup::request("restricted","default deny",true)?.with(CreateSecurityGroup::PROJECT,PROJECT)?,
        &path,&format!(r#"{{"name":"restricted","description":"default deny","project":"{PROJECT}","stateful":true}}"#),&group)?;
    let path = format!("{path}/{ID}");
    let update = UpdateSecurityGroup::request(ID)?
        .with(UpdateSecurityGroup::INBOUND_DEFAULT_POLICY, "accept")?;
    write(&review::<UpdateSecurityGroup>(&[ID])).rejects(&update, ContractError::Intent);
    let _ = write(&review::<UpdateSecurityGroup>(&[ID]).effects(&[NetworkPolicy])).exchange(
        update,
        Method::Patch,
        &path,
        Some(r#"{"inbound_default_policy":"accept"}"#),
        &group,
    );
    let full = SetSecurityGroup::request(SetSecurityGroupFields {
        id: ID,
        name: "deny",
        description: "all",
        enable_default_security: true,
        inbound_default_policy: "drop",
        outbound_default_policy: "drop",
        project_default: false,
        stateful: true,
    })?;
    let replace = review::<SetSecurityGroup>(&[ID]).effects(&[NetworkPolicy, Replace]);
    write(&replace.default_security(false)).rejects(&full, ContractError::Intent);
    let _=write(&replace.default_security(true)).exchange(full,Method::Put,&path,
        Some(r#"{"name":"deny","description":"all","enable_default_security":true,"inbound_default_policy":"drop","outbound_default_policy":"drop","project_default":false,"stateful":true}"#),
        &group);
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
fn outbound_ip_range_requires_network_base() -> Result<()> {
    let review = review::<CreateSecurityGroupRule>(&[ID]).effects(&[NetworkPolicy]);
    for cidr in ["10.0.0.1/0", "192.0.2.1/24", "2001:db8::1/64"] {
        write(&review).rejects(
            &CreateSecurityGroupRule::request(ID, "TCP", "inbound", "drop", cidr)?,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn rules_use_uppercase_protocol_single_port_clear_and_explicit_replacement() -> Result<()> {
    let path = format!("{INSTANCE}/security_groups/{ID}/rules");
    let rule = format!(
        r#"{{"id":"{OTHER}","zone":"fr-par-1","action":"accept","direction":"inbound","protocol":"TCP","ip_range":"192.0.2.0/24","position":1}}"#
    );
    let payload = format!(r#"{{"rule":{rule}}}"#);
    write(&review::<CreateSecurityGroupRule>(&[ID]).effects(&[NetworkPolicy])).created(
        CreateSecurityGroupRule::request(ID, "TCP", "inbound", "accept", "2001:DB8:0::/48")?,
        &path,
        r#"{"protocol":"TCP","direction":"inbound","action":"accept","ip_range":"2001:DB8:0::/48"}"#,
        &payload.replace("192.0.2.0/24", "2001:db8::/48"),
    )?;
    write(&review::<CreateSecurityGroupRule>(&[ID]).effects(&[NetworkPolicy])).created(
        CreateSecurityGroupRule::request(ID,"TCP","inbound","accept","192.0.2.0/24")?.with(CreateSecurityGroupRule::DEST_PORT_FROM,443)?,
        &path,r#"{"protocol":"TCP","direction":"inbound","action":"accept","ip_range":"192.0.2.0/24","dest_port_from":443}"#,
        &payload.replace(r#""position":1"#,r#""position":1,"dest_port_from":443"#))?;
    let item = format!("{path}/{OTHER}");
    let _ = write(&review::<UpdateSecurityGroupRule>(&[ID, OTHER]).effects(&[NetworkPolicy]))
        .exchange(
            UpdateSecurityGroupRule::request(ID, OTHER)?
                .with(UpdateSecurityGroupRule::DEST_PORT_FROM, 0)?
                .with(UpdateSecurityGroupRule::DEST_PORT_TO, 0)?,
            Method::Patch,
            &item,
            Some(r#"{"dest_port_from":0,"dest_port_to":0}"#),
            &payload,
        );
    let _=write(&review::<SetSecurityGroupRule>(&[ID,OTHER]).effects(&[Replace,NetworkPolicy])).exchange(
        SetSecurityGroupRule::request(SetSecurityGroupRuleFields {security_group_id:ID,
            security_group_rule_id:OTHER,id:OTHER,protocol:"TCP",direction:"inbound",action:"accept",
            ip_range:"192.0.2.0/24",position:1,editable:true})?,
        Method::Put,&item,Some(&format!(r#"{{"id":"{OTHER}","protocol":"TCP","direction":"inbound","action":"accept","ip_range":"192.0.2.0/24","position":1,"editable":true}}"#)),&payload);
    let entry = SetSecurityGroupRulesRequestRule::object()?
        .with(SetSecurityGroupRulesRequestRule::ID, OTHER)?
        .with(SetSecurityGroupRulesRequestRule::ACTION, "accept")?
        .with(SetSecurityGroupRulesRequestRule::PROTOCOL, "TCP")?
        .with(SetSecurityGroupRulesRequestRule::DIRECTION, "inbound")?
        .with(SetSecurityGroupRulesRequestRule::IP_RANGE, "192.0.2.0/24")?
        .with(SetSecurityGroupRulesRequestRule::POSITION, 1)?;
    let evidence = review::<SetSecurityGroupRules>(&[ID]).effects(&[Replace, NetworkPolicy]);
    let body = format!(
        r#"{{"rules":[{{"id":"{OTHER}","action":"accept","protocol":"TCP","direction":"inbound","ip_range":"192.0.2.0/24","position":1}}]}}"#
    );
    let _ = write(&evidence).exchange(
        SetSecurityGroupRules::request(ID, &[&entry])?,
        Method::Put,
        &path,
        Some(&body),
        &format!(r#"{{"rules":[{rule}]}}"#),
    );
    write(&evidence).rejects(
        &SetSecurityGroupRules::request(ID, &[&entry, &entry])?,
        ContractError::Duplicate,
    );
    write(&evidence).malformed(
        SetSecurityGroupRules::request(ID, &[&entry])?,
        Method::Put,
        &path,
        &body,
        r#"{"rules":[]}"#,
    )?;
    write(&evidence).malformed(
        SetSecurityGroupRules::request(ID, &[&entry])?,
        Method::Put,
        &path,
        &body,
        &format!(
            r#"{{"rules":[{}]}}"#,
            rule.replace("192.0.2.0/24", "0.0.0.0/0")
        ),
    )?;
    let _ = write(&review::<DeleteSecurityGroupRule>(&[ID, OTHER]).effects(&[NetworkPolicy]))
        .exchange(
            DeleteSecurityGroupRule::request(ID, OTHER)?,
            Method::Delete,
            &item,
            None,
            "",
        );
    Ok(())
}
