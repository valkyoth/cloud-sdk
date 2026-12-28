use super::*;

fn rule(cidr: &str) -> Result<Record<'_, ACLRuleSpec>> {
    ACLRuleSpec::object()?.with(ACLRuleSpec::IP_CIDR, cidr)
}

#[test]
fn acl_children_are_bound_to_the_cluster_and_the_observed_network() -> Result<()> {
    let old = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<GetAclRule>(&old);
    let path = format!("{BASE}/acls/{ACL}");
    let request = GetAclRule::request(ACL)?;
    let cx = approved(&evidence);
    cx.rejects(&GetAclRule::request(OTHER)?, ContractError::Scope);
    cx.rejects_body(&request, &path, &acl().replace("192.0.2.0/24", "0.0.0.0/0"));
    let _ = cx.exchange(request, Method::Get, &path, None, &acl());
    let delete = RedisReview::for_cluster::<DeleteAclRule>(&old);
    let request = DeleteAclRule::request(ACL)?;
    approved(&delete).rejects(&request, ContractError::Intent);
    let _ = approved(&delete.effects(&[WidenAcl])).exchange(
        request,
        Method::Delete,
        &path,
        None,
        &cluster().replace(&acl(), ""),
    );
    Ok(())
}

#[test]
fn replacing_with_a_subset_differs_from_widening() -> Result<()> {
    let old = read(&cluster())?;
    let add = RedisReview::for_cluster::<AddAclRules>(&old);
    let path = format!("{BASE}/clusters/{ID}/acls");
    let new = rule("198.51.100.0/24")?.with(ACLRuleSpec::DESCRIPTION, "new")?;
    let entries = [&new];
    let request = AddAclRules::request(ID, &entries)?;
    approved(&add).rejects(&request, ContractError::Intent);
    let extra = format!(r#"{{"id":"{OTHER}","ip_cidr":"198.51.100.0/24","description":"new"}}"#);
    let _ = approved(&add.effects(&[WidenAcl])).exchange(
        request,
        Method::Post,
        &path,
        Some(r#"{"acl_rules":[{"ip_cidr":"198.51.100.0/24","description":"new"}]}"#),
        &format!(r#"{{"acl_rules":[{extra},{}],"total_count":2}}"#, acl()),
    );
    let set = RedisReview::for_cluster::<SetAclRules>(&old).effects(&[ReplaceAcls]);
    let small = rule("192.0.2.12/32")?;
    let _ = approved(&set).exchange(
        SetAclRules::request(ID, &[&small])?,
        Method::Put,
        &path,
        Some(r#"{"acl_rules":[{"ip_cidr":"192.0.2.12/32"}]}"#),
        &format!(r#"{{"acl_rules":[{{"id":"{OTHER}","ip_cidr":"192.0.2.12/32"}}]}}"#),
    );
    for cidr in ["0.0.0.0/0", "192.0.2.0/23", "192.0.3.12/32"] {
        approved(&set).rejects(
            &SetAclRules::request(ID, &[&rule(cidr)?])?,
            ContractError::Intent,
        );
    }
    approved(&set).rejects(&SetAclRules::request(ID, &[])?, ContractError::Intent);
    Ok(())
}

#[test]
fn rules_require_canonical_distinct_ipv4_networks() -> Result<()> {
    let old = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<AddAclRules>(&old).effects(&[WidenAcl]);
    let cx = approved(&evidence);
    for invalid in [
        "::/0",
        "192.0.2.1/24",
        "192.0.2.1/33",
        "127.0.0.1",
        "invalid",
    ] {
        cx.rejects(
            &AddAclRules::request(ID, &[&rule(invalid)?])?,
            ContractError::Value,
        );
    }
    cx.rejects(&AddAclRules::request(ID, &[])?, ContractError::Missing);
    cx.rejects(
        &AddAclRules::request(ID, &[&ACLRuleSpec::object()?])?,
        ContractError::Missing,
    );
    cx.rejects(
        &AddAclRules::request(ID, &[&rule("192.0.2.0/24")?])?,
        ContractError::Duplicate,
    );
    let same = rule("192.0.2.1/32")?;
    cx.rejects(
        &AddAclRules::request(ID, &[&same, &same])?,
        ContractError::Duplicate,
    );
    cx.rejects(
        &AddAclRules::request(ID, &[&same; 257])?,
        ContractError::Limit,
    );
    Ok(())
}
