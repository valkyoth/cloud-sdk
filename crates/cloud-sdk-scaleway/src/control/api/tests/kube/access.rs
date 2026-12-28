use super::*;

const NET: &str = "192.0.2.0/24";

fn rule() -> String {
    format!(r#"{{"id":"{ACL}","ip":"{NET}","region":"fr-par","description":"office"}}"#)
}

#[test]
fn list_add_replace_and_delete_control_plane_access() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/acls");
    let list = approved(&review::<ListClusterACLRules>()).exchange(
        ListClusterACLRules::request(CLUSTER)?
            .with(ListClusterACLRules::PAGE, 1)?
            .with(ListClusterACLRules::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{path}?page=1&page_size=2"),
        None,
        &page("rules", &rule()),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let entry = ACLRuleRequest::object()?
        .with(ACLRuleRequest::IP, NET)?
        .with(ACLRuleRequest::DESCRIPTION, "office")?;
    let _ = approved(&review::<AddClusterACLRules>().rules(&[KubeAcl::Subnet(NET)])).exchange(
        AddClusterACLRules::request(CLUSTER, &[&entry])?,
        Method::Post,
        &path,
        Some(r#"{"acls":[{"ip":"192.0.2.0/24","description":"office"}]}"#),
        &format!(r#"{{"rules":[{}]}}"#, rule()),
    );
    let scw = ACLRuleRequest::object()?.with(ACLRuleRequest::SCALEWAY_RANGES, true)?;
    let rules = [KubeAcl::Subnet(NET), KubeAcl::ScalewayRanges];
    let _ = approved(
        &review::<SetClusterACLRules>()
            .disruption()
            .replace_all()
            .rules(&rules)
            .broad_access(),
    )
    .exchange(
        SetClusterACLRules::request(CLUSTER, &[&entry, &scw])?,
        Method::Put,
        &path,
        Some(r#"{"acls":[{"ip":"192.0.2.0/24","description":"office"},{"scaleway_ranges":true}]}"#),
        &format!(
            r#"{{"rules":[{{"id":"{GROUP}","scaleway_ranges":true,"region":"fr-par"}},{}]}}"#,
            rule()
        ),
    );
    let _ = approved(&review::<DeleteACLRule>().disruption().acl(id(ACL))).exchange(
        DeleteACLRule::request(ACL)?,
        Method::Delete,
        &format!("{ROOT}/acls/{ACL}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn no_implicit_acl_widening_or_removal() -> Result<()> {
    let r = review::<SetClusterACLRules>().disruption().replace_all();
    let empty = SetClusterACLRules::request(CLUSTER, &[])?;
    approved(&r.rules(&[])).rejects(&empty, ContractError::Intent);
    let add = review::<AddClusterACLRules>();
    for range in ["0.0.0.0/0", "::/0"] {
        let v = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, range)?;
        approved(&add.rules(&[KubeAcl::Subnet(range)])).rejects(
            &AddClusterACLRules::request(CLUSTER, &[&v])?,
            ContractError::Intent,
        );
    }
    let left = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "0.0.0.0/1")?;
    let right = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "128.0.0.0/1")?;
    approved(&r.rules(&[KubeAcl::Subnet("0.0.0.0/1"), KubeAcl::Subnet("128.0.0.0/1")])).rejects(
        &SetClusterACLRules::request(CLUSTER, &[&left, &right])?,
        ContractError::Intent,
    );
    let scw = ACLRuleRequest::object()?.with(ACLRuleRequest::SCALEWAY_RANGES, true)?;
    approved(&r.rules(&[KubeAcl::ScalewayRanges; 2]).broad_access()).rejects(
        &SetClusterACLRules::request(CLUSTER, &[&scw, &scw])?,
        ContractError::Duplicate,
    );
    approved(&add.rules(&[KubeAcl::ScalewayRanges])).rejects(
        &AddClusterACLRules::request(CLUSTER, &[&scw])?,
        ContractError::Intent,
    );
    let bad = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "192.0.2.1/24")?;
    approved(&add.rules(&[KubeAcl::Subnet("192.0.2.1/24")])).rejects(
        &AddClusterACLRules::request(CLUSTER, &[&bad])?,
        ContractError::Value,
    );
    let path = format!("{ROOT}/clusters/{CLUSTER}/acls");
    let foreign = rule().replace(
        "\"description\"",
        &format!(r#""cluster_id":"{POOL}","description""#),
    );
    approved(&review::<ListClusterACLRules>()).rejects_body(
        &ListClusterACLRules::request(CLUSTER)?,
        &path,
        &page("rules", &foreign),
    );
    approved(&review::<ListClusterACLRules>()).rejects_body(
        &ListClusterACLRules::request(CLUSTER)?,
        &path,
        &page("rules", &rule().replace(NET, "192.0.2.0/1e1")),
    );
    Ok(())
}
