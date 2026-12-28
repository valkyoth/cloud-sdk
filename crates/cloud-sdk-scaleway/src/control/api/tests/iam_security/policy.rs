use super::*;
use CheckPermissionsRequestPermission as Permission;

const SETS: &[&str] = &["IAMReadOnly"];
const POLICY_PATH: &str = "/iam/v1alpha1/policies";
const RULES_PATH: &str = "/iam/v1alpha1/rules";

fn grant() -> PolicyRule<'static> {
    PolicyRule {
        permissions: SETS,
        scope: RuleScope::Organization,
        deny: false,
        condition: None,
    }
}

fn rule() -> Result<Record<'static, RuleSpecs>> {
    RuleSpecs::object()?
        .with(RuleSpecs::PERMISSION_SET_NAMES, SETS)?
        .with(RuleSpecs::ORGANIZATION_ID, ORG)?
        .with(RuleSpecs::DENY, false)
}

fn policy(id: &str, user: bool) -> String {
    let subject = if user {
        format!(r#""user_id":"{USER}""#)
    } else {
        r#""no_principal":true"#.into()
    };
    format!(r#"{{"id":"{id}","name":"read","organization_id":"{ORG}","nb_rules":1,{subject}}}"#)
}

#[test]
fn rule_sets_match_without_order_but_review_is_exact() -> Result<()> {
    let id = rid(POLICY);
    let projects = [ok(ProjectId::new(PROJECT)), ok(ProjectId::new(OTHER))];
    let names = ["InstancesReadOnly", "BlockStorageReadOnly"];
    let project_rule = PolicyRule {
        permissions: &names,
        scope: RuleScope::Projects(&projects),
        deny: false,
        condition: None,
    };
    let forward = RuleSpecs::object()?
        .with(RuleSpecs::PERMISSION_SET_NAMES, &names)?
        .with(RuleSpecs::PROJECT_IDS, &[PROJECT, OTHER])?;
    let reverse = RuleSpecs::object()?
        .with(
            RuleSpecs::PERMISSION_SET_NAMES,
            &["BlockStorageReadOnly", "InstancesReadOnly"],
        )?
        .with(RuleSpecs::PROJECT_IDS, &[OTHER, PROJECT])?;
    let reversed = [ok(ProjectId::new(OTHER)), ok(ProjectId::new(PROJECT))];
    let reordered = PolicyRule {
        permissions: &["BlockStorageReadOnly", "InstancesReadOnly"],
        scope: RuleScope::Projects(&reversed),
        ..project_rule
    };
    recovery(IamSecurity::ReplaceRules(id, &[project_rule, reordered])).rejects(
        &SetRules::request(POLICY, &[&forward, &reverse])?,
        ContractError::Duplicate,
    );
    recovery(IamSecurity::ReplaceRules(id, &[project_rule])).rejects(
        &SetRules::request(POLICY, &[&reverse])?,
        ContractError::Intent,
    );
    let reviewed = [project_rule, grant()];
    let cx = recovery(IamSecurity::ReplaceRules(id, &reviewed));
    let org_rule = rule()?;
    let input = [&forward, &org_rule];
    let request = SetRules::request(POLICY, &input)?;
    let payload = format!(
        r#"{{"policy_id":"{POLICY}","rules":[{{"permission_set_names":["InstancesReadOnly","BlockStorageReadOnly"],"project_ids":["{PROJECT}","{OTHER}"]}},{{"permission_set_names":["IAMReadOnly"],"organization_id":"{ORG}","deny":false}}]}}"#
    );
    let reply = format!(
        r#"{{"rules":[{{"id":"{USER}","permission_set_names":["IAMReadOnly"],"organization_id":"{ORG}","deny":false}},{{"id":"{APP}","permission_set_names":["BlockStorageReadOnly","InstancesReadOnly"],"project_ids":["{OTHER}","{PROJECT}"],"deny":false}}]}}"#
    );
    rejected_reply(
        cx,
        &request,
        &reply.replace(OTHER, ORG),
        ContractError::Scope,
    );
    let _success = cx.exchange(request, Method::Put, RULES_PATH, Some(&payload), &reply);
    Ok(())
}

#[test]
fn create_attach_observe_clone_detach_revoke() -> Result<()> {
    let path = format!("{POLICY_PATH}/{POLICY}");
    let principal = PolicyPrincipal::User(rid(USER));
    let id = rid(POLICY);
    let reply = policy(POLICY, true);
    let rule = rule()?;
    let _create = recovery(IamSecurity::CreatePolicy("read",principal,&[grant()])).exchange(
        CreatePolicy::request("read",ORG)?.with(CreatePolicy::RULES,&[&rule])?
            .with(CreatePolicy::USER_ID,USER)?,Method::Post,POLICY_PATH,
        Some(&format!(r#"{{"name":"read","organization_id":"{ORG}","rules":[{{"permission_set_names":["IAMReadOnly"],"organization_id":"{ORG}","deny":false}}],"user_id":"{USER}"}}"#)),&reply);
    let _get = read().exchange(
        GetPolicy::request(POLICY)?,
        Method::Get,
        &path,
        None,
        &reply,
    );
    let listed = read().exchange(
        ListPolicies::request()?
            .with(ListPolicies::ORGANIZATION_ID, ORG)?
            .with(ListPolicies::USER_IDS, &[USER])?
            .with(ListPolicies::POLICY_IDS, &[POLICY])?,
        Method::Get,
        &format!("{POLICY_PATH}?organization_id={ORG}&user_ids={USER}&policy_ids={POLICY}"),
        None,
        &format!(r#"{{"policies":[{reply}],"total_count":1}}"#),
    );
    assert_eq!(listed.page().and_then(Page::total), Some(1));
    let copy = recovery(IamSecurity::ClonePolicy(id)).exchange(
        ClonePolicy::request(POLICY)?,
        Method::Post,
        &format!("{path}/clone"),
        Some("{}"),
        &policy(OTHER, false),
    );
    assert!(
        copy.data()?
            .get(Policy::ID)?
            .required()?
            .inspect(|s| s == OTHER)?
    );
    let _detach = recovery(IamSecurity::UpdatePolicy(
        id,
        Some(PolicyPrincipal::Unassigned),
    ))
    .exchange(
        UpdatePolicy::request(POLICY)?.with(UpdatePolicy::NO_PRINCIPAL, true)?,
        Method::Patch,
        &path,
        Some(r#"{"no_principal":true}"#),
        &policy(POLICY, false),
    );
    let _delete = recovery(IamSecurity::DeletePolicy(id)).exchange(
        DeletePolicy::request(POLICY)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn replace_list_and_clear_rules() -> Result<()> {
    let id = rid(POLICY);
    let proposed = PolicyRule {
        permissions: &["InstancesReadOnly"],
        scope: RuleScope::Projects(&[ok(ProjectId::new(PROJECT))]),
        deny: true,
        condition: Some("true"),
    };
    let rule = RuleSpecs::object()?
        .with(RuleSpecs::PERMISSION_SET_NAMES, proposed.permissions)?
        .with(RuleSpecs::PROJECT_IDS, &[PROJECT])?
        .with(RuleSpecs::CONDITION, "true")?
        .with(RuleSpecs::DENY, true)?;
    let details = format!(
        r#""permission_set_names":["InstancesReadOnly"],"condition":"true","project_ids":["{PROJECT}"],"deny":true"#
    );
    let observed = format!(r#"{{"id":"{OTHER}",{details}}}"#);
    let _replace = recovery(IamSecurity::ReplaceRules(id, &[proposed])).exchange(
        SetRules::request(POLICY, &[&rule])?,
        Method::Put,
        RULES_PATH,
        Some(&format!(
            r#"{{"policy_id":"{POLICY}","rules":[{{{details}}}]}}"#
        )),
        &format!(r#"{{"rules":[{observed}]}}"#),
    );
    let list = read().exchange(
        ListRules::request()?.with(ListRules::POLICY_ID, POLICY)?,
        Method::Get,
        &format!("{RULES_PATH}?policy_id={POLICY}"),
        None,
        &format!(r#"{{"rules":[{observed}],"total_count":1}}"#),
    );
    assert_eq!(list.page().map(Page::count), Some(1));
    let _clear = recovery(IamSecurity::ClearRules(id)).exchange(
        SetRules::request(POLICY, &[])?,
        Method::Put,
        RULES_PATH,
        Some(&format!(r#"{{"policy_id":"{POLICY}","rules":[]}}"#)),
        r#"{"rules":[]}"#,
    );
    Ok(())
}

#[test]
fn decisions_are_complete_but_not_implicit_authority() -> Result<()> {
    let check = Permission::object()?
        .with(Permission::SERVICE, "iam")?
        .with(Permission::NAME, "user")?
        .with(Permission::ACTION, "read")?
        .with(Permission::ORGANIZATION_ID, ORG)?;
    let cx = review(IamSecurity::CheckPermissions);
    let entries = [&check];
    let request = CheckPermissions::request(&entries)?;
    let path = "/iam/v1alpha1/check-permissions";
    let body = format!(
        r#"{{"permissions":[{{"service":"iam","name":"user","action":"read","organization_id":"{ORG}"}}]}}"#
    );
    for (decision, allowed) in [("allow", true), ("deny", false)] {
        let reply = cx.exchange(
            CheckPermissions::request(&entries)?,
            Method::Post,
            path,
            Some(&body),
            &format!(r#"{{"responses":[{{"decision":"{decision}"}}]}}"#),
        );
        assert_eq!(reply.all_allowed()?, allowed);
    }
    rejected_reply(cx, &request, r#"{"responses":[]}"#, ContractError::Scope);
    rejected_reply(
        cx,
        &request,
        r#"{"responses":[{"decision":"future"}]}"#,
        ContractError::Value,
    );
    cx.rejects(
        &CheckPermissions::request(&[&check, &check])?,
        ContractError::Duplicate,
    );
    cx.rejects(&CheckPermissions::request(&[])?, ContractError::Limit);
    Case {
        account: project(),
        ..cx
    }
    .rejects(&request, ContractError::Scope);
    let no_name = Permission::object()?.with(Permission::PROJECT_ID, PROJECT)?;
    Case {
        account: project(),
        ..cx
    }
    .rejects(
        &CheckPermissions::request(&[&no_name])?,
        ContractError::Missing,
    );
    Ok(())
}

#[test]
fn project_decisions_do_not_span_tenants() -> Result<()> {
    let cx = Case {
        account: project(),
        ..review(IamSecurity::CheckPermissions)
    };
    let check = Permission::object()?
        .with(Permission::SERVICE, "instance")?
        .with(Permission::NAME, "server")?
        .with(Permission::ACTION, "read")?
        .with(Permission::PROJECT_ID, PROJECT)?;
    let entries = [&check];
    let request = CheckPermissions::request(&entries)?;
    review(IamSecurity::CheckPermissions).rejects(&request, ContractError::Scope);
    let result = cx.exchange(request,Method::Post,"/iam/v1alpha1/check-permissions",
        Some(&format!(r#"{{"permissions":[{{"service":"instance","name":"server","action":"read","project_id":"{PROJECT}"}}]}}"#)),
        r#"{"responses":[{"decision":"allow"}]}"#);
    assert!(result.all_allowed()?);
    let foreign = Permission::object()?
        .with(Permission::SERVICE, "instance")?
        .with(Permission::NAME, "server")?
        .with(Permission::ACTION, "read")?
        .with(Permission::PROJECT_ID, OTHER)?;
    cx.rejects(
        &CheckPermissions::request(&[&foreign])?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn wrong_principal_and_stale_identity() -> Result<()> {
    let id = rid(POLICY);
    review(IamSecurity::DeletePolicy(id))
        .rejects(&DeletePolicy::request(POLICY)?, ContractError::Intent);
    review(IamSecurity::ClearRules(id))
        .rejects(&SetRules::request(POLICY, &[])?, ContractError::Intent);
    read().rejects(&ListRules::request()?, ContractError::Missing);
    let update = UpdatePolicy::request(POLICY)?.with(UpdatePolicy::APPLICATION_ID, USER)?;
    recovery(IamSecurity::UpdatePolicy(
        id,
        Some(PolicyPrincipal::User(rid(USER))),
    ))
    .rejects(&update, ContractError::Intent);
    recovery(IamSecurity::UpdatePolicy(id, None)).rejects(&update, ContractError::Intent);
    recovery(IamSecurity::UpdatePolicy(
        id,
        Some(PolicyPrincipal::Unassigned),
    ))
    .rejects(
        &UpdatePolicy::request(POLICY)?.with(UpdatePolicy::NO_PRINCIPAL, false)?,
        ContractError::Combination,
    );
    read().rejects(
        &ListPolicies::request()?
            .with(ListPolicies::ORGANIZATION_ID, ORG)?
            .with(ListPolicies::USER_IDS, &[USER])?
            .with(ListPolicies::NO_PRINCIPAL, true)?,
        ContractError::Combination,
    );
    rejected_reply(
        recovery(IamSecurity::ClonePolicy(id)),
        &ClonePolicy::request(POLICY)?,
        &policy(POLICY, true),
        ContractError::Scope,
    );
    rejected_reply(
        read(),
        &GetPolicy::request(POLICY)?,
        &policy(OTHER, true),
        ContractError::Scope,
    );
    let other = Case {
        intent: read().intent.iam_security(
            ok(OrganizationId::new(OTHER)),
            IamSecurity::DeletePolicy(id),
        ),
        ..read()
    };
    other.rejects(&DeletePolicy::request(POLICY)?, ContractError::Scope);
    Ok(())
}

#[test]
fn privilege_widening_and_partial_rule_results() -> Result<()> {
    let id = rid(POLICY);
    let rule = rule()?;
    let rules = [&rule];
    let request = SetRules::request(POLICY, &rules)?;
    let wider = PolicyRule {
        permissions: &["IAMFullAccess"],
        ..grant()
    };
    recovery(IamSecurity::ReplaceRules(id, &[wider])).rejects(&request, ContractError::Intent);
    recovery(IamSecurity::ReplaceRules(
        id,
        &[PolicyRule {
            condition: Some("false"),
            ..grant()
        }],
    ))
    .rejects(&request, ContractError::Intent);
    let deny = PolicyRule {
        deny: true,
        ..grant()
    };
    recovery(IamSecurity::ReplaceRules(id, &[deny])).rejects(&request, ContractError::Intent);
    recovery(IamSecurity::ReplaceRules(id, &[]))
        .rejects(&SetRules::request(POLICY, &[])?, ContractError::Combination);
    recovery(IamSecurity::ClearRules(id)).rejects(&request, ContractError::Intent);
    recovery(IamSecurity::ReplaceRules(id, &[grant(), grant()])).rejects(
        &SetRules::request(POLICY, &[&rule, &rule])?,
        ContractError::Duplicate,
    );
    let duplicate = RuleSpecs::object()?
        .with(RuleSpecs::ORGANIZATION_ID, ORG)?
        .with(RuleSpecs::PERMISSION_SET_NAMES, &["IAMReadOnly"; 2])?;
    recovery(IamSecurity::ReplaceRules(id, &[grant()])).rejects(
        &SetRules::request(POLICY, &[&duplicate])?,
        ContractError::Duplicate,
    );
    let wrong = RuleSpecs::object()?
        .with(RuleSpecs::ORGANIZATION_ID, OTHER)?
        .with(RuleSpecs::PERMISSION_SET_NAMES, SETS)?;
    recovery(IamSecurity::ReplaceRules(id, &[grant()]))
        .rejects(&SetRules::request(POLICY, &[&wrong])?, ContractError::Scope);
    let empty = RuleSpecs::object()?
        .with(RuleSpecs::PROJECT_IDS, &[])?
        .with(RuleSpecs::PERMISSION_SET_NAMES, SETS)?;
    recovery(IamSecurity::ReplaceRules(
        id,
        &[PolicyRule {
            scope: RuleScope::Projects(&[]),
            ..grant()
        }],
    ))
    .rejects(
        &SetRules::request(POLICY, &[&empty])?,
        ContractError::Missing,
    );
    let denied = RuleSpecs::object()?
        .with(RuleSpecs::ORGANIZATION_ID, ORG)?
        .with(RuleSpecs::PERMISSION_SET_NAMES, SETS)?
        .with(RuleSpecs::DENY, true)?;
    rejected_exchange(
        recovery(IamSecurity::ReplaceRules(id, &[deny])),
        &SetRules::request(POLICY, &[&denied])?,
        Method::Put,
        RULES_PATH,
        &format!(
            r#"{{"policy_id":"{POLICY}","rules":[{{"permission_set_names":["IAMReadOnly"],"organization_id":"{ORG}","deny":true}}]}}"#
        ),
        &format!(
            r#"{{"rules":[{{"id":"{OTHER}","permission_set_names":["IAMReadOnly"],"organization_id":"{ORG}","deny":false}}]}}"#
        ),
        ContractError::Scope,
    );
    Ok(())
}
