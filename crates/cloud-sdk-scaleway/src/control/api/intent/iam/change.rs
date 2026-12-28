use super::*;

/// Principal type matters even when two resources have the same UUID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IamPrincipal<'a> {
    /// An IAM user, not an account-root user ID.
    User(ResourceId<'a>),
    /// An IAM application.
    Application(ResourceId<'a>),
}

/// Evidence of a fresh, independent IAM identity review. Never a server grant.
///
/// Review the exact encoded record as well, including tags and other mutable
/// attributes. For member lists supply both sets in the reviewed wire order.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum IamChange<'a> {
    /// Create an application of this name.
    CreateApplication(&'a str),
    /// Edit this application.
    UpdateApplication(ResourceId<'a>),
    /// Delete this application, accounting for dependent access.
    DeleteApplication(ResourceId<'a>),
    /// Create a group of this name.
    CreateGroup(&'a str),
    /// Edit this group.
    UpdateGroup(ResourceId<'a>),
    /// Delete this group.
    DeleteGroup(ResourceId<'a>),
    /// Add one principal to a group.
    AddMember(ResourceId<'a>, IamPrincipal<'a>),
    /// Add users and applications without replacing current members.
    AddMembers(ResourceId<'a>, &'a [ResourceId<'a>], &'a [ResourceId<'a>]),
    /// Remove one principal from a group.
    RemoveMember(ResourceId<'a>, IamPrincipal<'a>),
    /// Replace both sets, potentially revoking existing access.
    ReplaceMembers(ResourceId<'a>, &'a [ResourceId<'a>], &'a [ResourceId<'a>]),
    /// Explicitly remove every member of this group.
    ClearMembers(ResourceId<'a>),
    /// Invite a guest at this address.
    InviteGuest(&'a str),
    /// Create a managed member and review any credential delivery.
    CreateMember {
        /// Member email address.
        email: &'a str,
        /// Optional custom login.
        username: Option<&'a str>,
        /// Explicit approval to send the password by email.
        send_password_email: bool,
        /// Explicit approval to send onboarding mail.
        send_welcome_email: bool,
    },
    /// Edit this user, optionally changing their email to the supplied address.
    UpdateUser(ResourceId<'a>, Option<&'a str>),
    /// Remove this user, including their keys and orphaning direct policies.
    DeleteUser(ResourceId<'a>),
    /// Lock this user after checking independent recovery access.
    LockUser(ResourceId<'a>),
    /// Restore access for this user.
    UnlockUser(ResourceId<'a>),
    /// Change this user's login to the reviewed username.
    UpdateUsername(ResourceId<'a>, &'a str),
    /// Change this user's password.
    UpdatePassword(ResourceId<'a>),
    /// Begin MFA enrollment for this user.
    CreateMfa(ResourceId<'a>),
    /// Complete enrollment for this user and handle recovery codes.
    ValidateMfa(ResourceId<'a>),
    /// Disable MFA for this user after verifying a recovery path.
    DeleteMfa(ResourceId<'a>),
    /// Request a one-time connection token for this user.
    InitiateConnection(ResourceId<'a>),
    /// Join this user to the independently verified connection.
    JoinConnection(ResourceId<'a>),
    /// Remove the second user from the first user's connection.
    RemoveConnection(ResourceId<'a>, ResourceId<'a>),
    /// Register the reviewed public key in this project.
    CreateSshKey(ProjectId<'a>, SshPublicKey<'a>),
    /// Edit this key in this project. The last field is the exact disabled flag,
    /// or `None` for a rename without any access change.
    UpdateSshKey(ProjectId<'a>, ResourceId<'a>, Option<bool>),
    /// Remove this key from the reviewed project.
    DeleteSshKey(ProjectId<'a>, ResourceId<'a>),
}

pub(super) fn check(s: Subject<'_>, op: &str, change: IamChange<'_>) -> Result<()> {
    let target = |name, resource: ResourceId<'_>| -> Result<bool> {
        Ok(required(s, name)? == resource.as_str())
    };
    let user = |id| target("user_id", id);
    let group = |id| target("group_id", id);
    let key = |project, id| -> Result<bool> {
        Ok(s.account().project() == Some(project) && target("ssh_key_id", id)?)
    };
    let matches = match (op, change) {
        ("CreateApplication", IamChange::CreateApplication(name))
        | ("CreateGroup", IamChange::CreateGroup(name)) => required(s, "name")? == name,
        ("UpdateApplication", IamChange::UpdateApplication(id))
        | ("DeleteApplication", IamChange::DeleteApplication(id)) => target("application_id", id)?,
        ("UpdateGroup", IamChange::UpdateGroup(id))
        | ("DeleteGroup", IamChange::DeleteGroup(id)) => group(id)?,
        ("AddGroupMember", IamChange::AddMember(id, principal))
        | ("RemoveGroupMember", IamChange::RemoveMember(id, principal)) => {
            group(id)?
                && match principal {
                    IamPrincipal::User(uid) => s.get("application_id").is_none() && user(uid)?,
                    IamPrincipal::Application(app) => {
                        s.get("user_id").is_none() && target("application_id", app)?
                    }
                }
        }
        ("AddGroupMembers", IamChange::AddMembers(id, users, apps))
        | ("SetGroupMembers", IamChange::ReplaceMembers(id, users, apps)) => {
            if users.is_empty() && apps.is_empty() {
                return Err(ContractError::Combination);
            }
            group(id)? && same(s, "user_ids", users)? && same(s, "application_ids", apps)?
        }
        ("SetGroupMembers", IamChange::ClearMembers(id)) => {
            group(id)? && same(s, "user_ids", &[])? && same(s, "application_ids", &[])?
        }
        ("CreateUser", IamChange::InviteGuest(address)) => {
            email(address)?;
            s.get("member").is_none() && required(s, "email")? == address
        }
        (
            "CreateUser",
            IamChange::CreateMember {
                email: address,
                username,
                send_password_email,
                send_welcome_email,
            },
        ) => {
            let Some(Part::Object(fields)) = s.get("member") else {
                return Err(ContractError::Intent);
            };
            let member = Subject { fields, ..s };
            profile(member)?;
            required(member, "email")? == address
                && optional(member, "username")? == username
                && flag(member, "send_password_email")?.unwrap_or(false) == send_password_email
                && flag(member, "send_welcome_email")?.unwrap_or(false) == send_welcome_email
        }
        ("UpdateUser", IamChange::UpdateUser(id, address)) => {
            profile(s)?;
            user(id)? && optional(s, "email")? == address
        }
        ("UpdateUserPassword", IamChange::UpdatePassword(id)) => {
            label(required(s, "password")?, 1_024)?;
            user(id)?
        }
        ("UpdateUserUsername", IamChange::UpdateUsername(id, name)) => {
            label(required(s, "username")?, 254)?;
            user(id)? && required(s, "username")? == name
        }
        ("LockUser", IamChange::LockUser(id))
        | ("UnlockUser", IamChange::UnlockUser(id))
        | ("DeleteUser", IamChange::DeleteUser(id))
        | ("CreateUserMFAOTP", IamChange::CreateMfa(id))
        | ("DeleteUserMFAOTP", IamChange::DeleteMfa(id))
        | ("ValidateUserMFAOTP", IamChange::ValidateMfa(id))
        | ("InitiateUserConnection", IamChange::InitiateConnection(id)) => user(id)?,
        ("JoinUserConnection", IamChange::JoinConnection(id)) => {
            label(required(s, "token")?, 4_096)?;
            user(id)?
        }
        ("RemoveUserConnection", IamChange::RemoveConnection(from, to)) => {
            from != to && user(from)? && target("target_user_id", to)?
        }
        ("CreateSSHKey", IamChange::CreateSshKey(project, public)) => {
            s.account().project() == Some(project) && required(s, "public_key")? == public.line()
        }
        ("UpdateSSHKey", IamChange::UpdateSshKey(project, id, disabled)) => {
            key(project, id)? && flag(s, "disabled")? == disabled
        }
        ("DeleteSSHKey", IamChange::DeleteSshKey(project, id)) => key(project, id)?,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}

fn same(s: Subject<'_>, name: &str, ids: &[ResourceId<'_>]) -> Result<bool> {
    let Some(Part::Array(items)) = s.get(name) else {
        return Ok(ids.is_empty());
    };
    if items.len() != ids.len() {
        return Ok(false);
    }
    for (item, id) in items.iter().zip(ids) {
        if item.text()? != id.as_str() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn flag(s: Subject<'_>, name: &str) -> Result<Option<bool>> {
    match s.get(name) {
        None => Ok(None),
        Some(Part::Bool(b)) => Ok(Some(*b)),
        _ => Err(ContractError::Value),
    }
}

fn optional<'a>(s: Subject<'a>, name: &str) -> Result<Option<&'a str>> {
    s.get(name).map(Part::text).transpose()
}

fn profile(s: Subject<'_>) -> Result<()> {
    if let Some(address) = optional(s, "email")? {
        email(address)?;
    }
    for (key, limit) in [
        ("username", 254),
        ("first_name", 255),
        ("last_name", 255),
        ("phone_number", 64),
        ("locale", 35),
        ("password", 1_024),
    ] {
        if let Some(value) = optional(s, key)? {
            label(value, limit)?;
        }
    }
    Ok(())
}

fn email(value: &str) -> Result<()> {
    label(value, 254)?;
    let (local, domain) = value.split_once('@').ok_or(ContractError::Value)?;
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || domain.split('.').any(str::is_empty)
        || value.contains(char::is_whitespace)
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
