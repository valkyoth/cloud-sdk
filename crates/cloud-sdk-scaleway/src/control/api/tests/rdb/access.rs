use super::*;

#[test]
fn database_creation_and_reviewed_unmanaged_removal() -> Result<()> {
    let create = || CreateDatabase::request(DB, "shop");
    write(
        &review(&create()?, RdbChange::Provision),
        create()?,
        Method::Post,
        &format!("instances/{DB}/databases"),
        Some(r#"{"name":"shop"}"#),
        database(),
    );
    let delete = || DeleteDatabase::request(DB, "shop");
    write(
        &review(&delete()?, RdbChange::Delete)
            .evidence(RdbEvidence::Database {
                instance: id(DB),
                name: "shop",
                managed: false,
            })
            .retention(time(END), None),
        delete()?,
        Method::Delete,
        &format!("instances/{DB}/databases/shop"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn user_creation_password_rotation_grant_and_revocation() -> Result<()> {
    let path = format!("instances/{DB}/users");
    let password = sample_password(9);
    let create = || CreateUser::request(DB, "alice", &password, false);
    write(
        &review(&create()?, RdbChange::Credentials),
        create()?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"name":"alice","password":"{password}","is_admin":false}}"#
        )),
        user(),
    );
    let update = || UpdateUser::request(DB, "alice")?.with(UpdateUser::PASSWORD, &password);
    write(
        &review(&update()?, RdbChange::Credentials).evidence(alice(false, true)),
        update()?,
        Method::Patch,
        &format!("{path}/alice"),
        Some(&format!(r#"{{"password":"{password}"}}"#)),
        user(),
    );
    let grant = || SetPrivilege::request(DB, "shop", "alice", "readonly");
    write(
        &review(&grant()?, RdbChange::Grant).privileges(),
        grant()?,
        Method::Put,
        &format!("instances/{DB}/privileges"),
        Some(r#"{"database_name":"shop","user_name":"alice","permission":"readonly"}"#),
        privilege(),
    );
    let delete = || DeleteUser::request(DB, "alice");
    write(
        &review(&delete()?, RdbChange::Revoke)
            .privileges()
            .evidence(alice(false, true)),
        delete()?,
        Method::Delete,
        &format!("{path}/alice"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn acl_delete_keeps_its_json_body() -> Result<()> {
    let path = format!("instances/{DB}/acls");
    let item = ACLRuleRequest::object()?
        .with(ACLRuleRequest::IP, "192.0.2.0/24")?
        .with(ACLRuleRequest::DESCRIPTION, "office")?;
    let items = [&item];
    let body = Some(r#"{"rules":[{"ip":"192.0.2.0/24","description":"office"}]}"#);
    let response = format!(r#"{{"rules":[{}]}}"#, rule());
    let add = || AddInstanceACLRules::request(DB, &items);
    write(
        &review(&add()?, RdbChange::Append).network_change(),
        add()?,
        Method::Post,
        &path,
        body,
        &response,
    );
    let replace = || SetInstanceACLRules::request(DB, &items);
    write(
        &review(&replace()?, RdbChange::Replace).network_change(),
        replace()?,
        Method::Put,
        &path,
        body,
        &response,
    );
    let delete = || DeleteInstanceACLRules::request(DB, &["192.0.2.0/24"]);
    write(
        &review(&delete()?, RdbChange::Remove).network_change(),
        delete()?,
        Method::Delete,
        &path,
        Some(r#"{"acl_rule_ips":["192.0.2.0/24"]}"#),
        r#"{"rules":[]}"#,
    );
    Ok(())
}

#[test]
fn add_set_delete_mutable_settings() -> Result<()> {
    let path = format!("instances/{DB}/settings");
    let value = InstanceSettingInput::object()?
        .with(InstanceSettingInput::NAME, "work_mem")?
        .with(InstanceSettingInput::VALUE, "4MB")?;
    let items = [&value];
    let body = r#"{"settings":[{"name":"work_mem","value":"4MB"}]}"#;
    let mutable = RdbEvidence::Settings(id(DB), &["work_mem"]);
    let add = || AddInstanceSettings::request(DB, &items);
    write(
        &review(&add()?, RdbChange::Append)
            .interruption()
            .evidence(mutable),
        add()?,
        Method::Post,
        &path,
        Some(body),
        body,
    );
    let set = || SetInstanceSettings::request(DB, &items);
    write(
        &review(&set()?, RdbChange::Replace)
            .interruption()
            .evidence(mutable),
        set()?,
        Method::Put,
        &path,
        Some(body),
        body,
    );
    let delete = || DeleteInstanceSettings::request(DB, &["work_mem"]);
    write(
        &review(&delete()?, RdbChange::Remove)
            .interruption()
            .evidence(mutable),
        delete()?,
        Method::Delete,
        &path,
        Some(r#"{"setting_names":["work_mem"]}"#),
        r#"{"settings":[]}"#,
    );
    Ok(())
}
