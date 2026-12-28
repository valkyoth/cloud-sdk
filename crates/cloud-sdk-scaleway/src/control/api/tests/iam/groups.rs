use super::*;
use alloc::string::String;

fn group(users: &str, apps: &str) -> String {
    format!(
        r#"{{"id":"{GROUP}","organization_id":"{ORG}","name":"ops","user_ids":[{users}],"application_ids":[{apps}]}}"#
    )
}

#[test]
fn groups() -> Result<()> {
    let reply = group("", "");
    let _create = review(IamChange::CreateGroup("ops")).exchange(
        CreateGroup::request(ORG, "ops")?,
        Method::Post,
        "/iam/v1alpha1/groups",
        Some(&format!(r#"{{"organization_id":"{ORG}","name":"ops"}}"#)),
        &reply,
    );
    let path = format!("/iam/v1alpha1/groups/{GROUP}");
    let _get = read().exchange(GetGroup::request(GROUP)?, Method::Get, &path, None, &reply);
    let _update = review(IamChange::UpdateGroup(rid(GROUP))).exchange(
        UpdateGroup::request(GROUP)?.with(UpdateGroup::DESCRIPTION, "tools")?,
        Method::Patch,
        &path,
        Some(r#"{"description":"tools"}"#),
        &reply,
    );
    let page = read().exchange(
        ListGroups::request()?
            .with(ListGroups::ORGANIZATION_ID, ORG)?
            .with(ListGroups::GROUP_IDS, &[GROUP])?,
        Method::Get,
        &format!("/iam/v1alpha1/groups?organization_id={ORG}&group_ids={GROUP}"),
        None,
        &format!(r#"{{"groups":[{reply}],"total_count":1}}"#),
    );
    assert_eq!(page.page().map(Page::count), Some(1));
    let _delete = review(IamChange::DeleteGroup(rid(GROUP))).exchange(
        DeleteGroup::request(GROUP)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn add_remove_replace_and_clear() -> Result<()> {
    let id = rid(GROUP);
    let path = format!("/iam/v1alpha1/groups/{GROUP}");
    let user = format!(r#""{USER}""#);
    let app = format!(r#""{APP}""#);
    let _add = review(IamChange::AddMember(id, IamPrincipal::User(rid(USER)))).exchange(
        AddGroupMember::request(GROUP)?.with(AddGroupMember::USER_ID, USER)?,
        Method::Post,
        &format!("{path}/add-member"),
        Some(&format!(r#"{{"user_id":{user}}}"#)),
        &group(&user, ""),
    );
    let _many = review(IamChange::AddMembers(id, &[], &[rid(APP)])).exchange(
        AddGroupMembers::request(GROUP)?.with(AddGroupMembers::APPLICATION_IDS, &[APP])?,
        Method::Post,
        &format!("{path}/add-members"),
        Some(&format!(r#"{{"application_ids":[{app}]}}"#)),
        &group(&user, &app),
    );
    let _remove = review(IamChange::RemoveMember(
        id,
        IamPrincipal::Application(rid(APP)),
    ))
    .exchange(
        RemoveGroupMember::request(GROUP)?.with(RemoveGroupMember::APPLICATION_ID, APP)?,
        Method::Post,
        &format!("{path}/remove-member"),
        Some(&format!(r#"{{"application_id":{app}}}"#)),
        &group(&user, ""),
    );
    let _replace = review(IamChange::ReplaceMembers(
        id,
        &[rid(USER), rid(OTHER)],
        &[rid(APP)],
    ))
    .exchange(
        SetGroupMembers::request(GROUP, &[USER, OTHER], &[APP])?,
        Method::Put,
        &format!("{path}/members"),
        Some(&format!(
            r#"{{"user_ids":[{user},"{OTHER}"],"application_ids":[{app}]}}"#
        )),
        &group(&format!(r#""{OTHER}",{user}"#), &app),
    );
    let _clear = review(IamChange::ClearMembers(id)).exchange(
        SetGroupMembers::request(GROUP, &[], &[])?,
        Method::Put,
        &format!("{path}/members"),
        Some(r#"{"user_ids":[],"application_ids":[]}"#),
        &group("", ""),
    );
    Ok(())
}

#[test]
fn malformed_grants_and_partial_membership_are_not_success() -> Result<()> {
    let id = rid(GROUP);
    let users = [rid(USER)];
    let add = review(IamChange::AddMembers(id, &users, &[]));
    let replace = review(IamChange::ReplaceMembers(id, &users, &[]));
    let request = SetGroupMembers::request(GROUP, &[USER], &[])?;
    add.rejects(&request, ContractError::Intent);
    replace.rejects(
        &SetGroupMembers::request(GROUP, &[OTHER], &[])?,
        ContractError::Intent,
    );
    replace.rejects(
        &SetGroupMembers::request(GROUP, &[USER, USER], &[])?,
        ContractError::Duplicate,
    );
    replace.rejects(
        &SetGroupMembers::request(GROUP, &["bogus"], &[])?,
        ContractError::Value,
    );
    review(IamChange::ReplaceMembers(id, &[], &[])).rejects(
        &SetGroupMembers::request(GROUP, &[], &[])?,
        ContractError::Combination,
    );
    review(IamChange::AddMembers(id, &[], &[])).rejects(
        &AddGroupMembers::request(GROUP)?,
        ContractError::Combination,
    );
    let one = review(IamChange::AddMember(id, IamPrincipal::User(rid(USER))));
    one.rejects(
        &AddGroupMember::request(GROUP)?.with(AddGroupMember::APPLICATION_ID, USER)?,
        ContractError::Intent,
    );
    one.rejects(
        &AddGroupMember::request(GROUP)?
            .with(AddGroupMember::USER_ID, USER)?
            .with(AddGroupMember::APPLICATION_ID, APP)?,
        ContractError::Combination,
    );
    let batch = AddGroupMembers::request(GROUP)?.with(AddGroupMembers::USER_IDS, &[USER])?;
    rejected_exchange(
        add,
        &batch,
        Method::Post,
        &format!("/iam/v1alpha1/groups/{GROUP}/add-members"),
        &format!(r#"{{"user_ids":["{USER}"]}}"#),
        &group("", ""),
        ContractError::Scope,
    );
    rejected_reply(
        replace,
        &request,
        &group(&format!(r#""{USER}""#), &format!(r#""{APP}""#)),
        ContractError::Scope,
    );
    rejected_reply(
        replace,
        &request,
        &group(&format!(r#""{USER}","{USER}""#), ""),
        ContractError::Duplicate,
    );
    rejected_reply(
        replace,
        &request,
        &format!(r#"{{"id":"{GROUP}","organization_id":"{ORG}","all_users":true}}"#),
        ContractError::Scope,
    );
    Ok(())
}
