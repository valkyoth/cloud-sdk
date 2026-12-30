use super::*;

pub(super) const USER: &str =
    r#"{"name":"report","roles":[{"role":"read","database_name":"orders"}]}"#;
const NEW: &str = r#"{"name":"report","roles":[]}"#;

pub(super) fn users(
    db: &ControlResponse<v1::GetInstance>,
) -> Result<ControlResponse<v1::ListUsers>> {
    use v1::ListUsers as List;
    Ok(exchange!(
        List::request(ID)?
            .with(List::NAME, "report")?
            .with(List::ORDER_BY, "name_asc")?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 2)?,
        |r| r.instance(db),
        Get,
        &format!("{V1}/instances/{ID}/users?name=report&order_by=name_asc&page=1&page_size=2"),
        None,
        &format!(r#"{{"users":[{USER}],"total_count":1}}"#)
    ))
}

#[test]
fn certificates_are_bounded_json_files_and_database_names_are_protected() -> Result<()> {
    use v1::ListDatabases as List;
    let db = parent()?;
    let path = format!("{V1}/instances/{ID}");
    let cert = exchange!(
        v1::GetInstanceCertificate::request(ID)?,
        |r| r.instance(&db),
        Get,
        &format!("{path}/certificate"),
        None,
        CERT
    );
    let content = cert.data()?.get(v1::File::CONTENT)?.required()?;
    assert_eq!(format!("{content:?}"), "Observed([redacted])");
    assert!(content.inspect(|s| s == "Y2VydA==")?);
    let list = exchange!(
        List::request(ID)?
            .with(List::ORDER_BY, "name_desc")?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 5)?,
        |r| r.instance(&db),
        Get,
        &format!("{path}/databases?order_by=name_desc&page=1&page_size=5"),
        None,
        r#"{"databases":[{"name":"orders"},{"name":"admin"}],"total_count":2}"#
    );
    assert_eq!(list.page().map(Page::count), Some(2));
    let old = alpha_parent()?;
    let _ = exchange!(
        alpha::GetInstanceCertificate::request(ID)?,
        |r| r.alpha_instance(&old),
        Get,
        &format!("{ALPHA}/instances/{ID}/certificate"),
        None,
        CERT
    );
    Ok(())
}

#[test]
fn user_lifecycle_and_exact_set_replacement() -> Result<()> {
    use v1::*;
    let db = parent()?;
    let path = format!("{V1}/instances/{ID}");
    let password = sample_password(12);
    let _ = exchange!(
        CreateUser::request(ID, "report", &password)?,
        |r| r.instance(&db).change(Change::CreateUser),
        Post,
        &format!("{path}/users"),
        Some(&format!(r#"{{"name":"report","password":"{password}"}}"#)),
        NEW
    );
    let before = users(&db)?;
    let replacement = sample_password(11);
    let _ = exchange!(
        UpdateUser::request(ID, "report", &replacement)?,
        |r| r.instance(&db).users(&before).change(Change::UpdateUser),
        Patch,
        &format!("{path}/users/report"),
        Some(&format!(r#"{{"password":"{replacement}"}}"#)),
        USER
    );
    let write = UserRole::object()?
        .with(UserRole::ROLE, "read_write")?
        .with(UserRole::DATABASE_NAME, "orders")?;
    let read = UserRole::object()?
        .with(UserRole::ROLE, "read")?
        .with(UserRole::ANY_DATABASE, true)?;
    let roles = [&write, &read];
    let _ = exchange!(
        SetUserRole::request(ID, "report", &roles)?,
        |r| r.instance(&db).users(&before).change(Change::ReplaceRoles {
            elevated: true,
            revoke_all: false
        }),
        Put,
        &format!("{path}/set-user-roles"),
        Some(
            r#"{"user_name":"report","roles":[{"role":"read_write","database_name":"orders"},{"role":"read","any_database":true}]}"#
        ),
        r#"{"name":"report","roles":[{"role":"read","any_database":true},{"role":"read_write","database_name":"orders"}]}"#
    );
    let _ = exchange!(
        DeleteUser::request(ID, "report")?,
        |r| r.instance(&db).users(&before).change(Change::DeleteUser),
        Delete,
        &format!("{path}/users/report"),
        None,
        ""
    );
    Ok(())
}

#[test]
fn alpha_user_role_path_and_explicit_revoke() -> Result<()> {
    use alpha::*;
    let db = alpha_parent()?;
    let path = format!("{ALPHA}/instances/{ID}");
    let password = sample_password(12);
    let _ = exchange!(
        CreateUser::request(ID, "report", &password)?,
        |r| r.alpha_instance(&db).change(Change::CreateUser),
        Post,
        &format!("{path}/users"),
        Some(&format!(r#"{{"name":"report","password":"{password}"}}"#)),
        NEW
    );
    let account = USER.replace("database_name", "database");
    let before = exchange!(
        ListUsers::request(ID)?
            .with(ListUsers::NAME, "report")?
            .with(ListUsers::ORDER_BY, "name_desc")?
            .with(ListUsers::PAGE, 1)?
            .with(ListUsers::PAGE_SIZE, 2)?,
        |r| r.alpha_instance(&db),
        Get,
        &format!("{path}/users?name=report&order_by=name_desc&page=1&page_size=2"),
        None,
        &format!(r#"{{"users":[{account}],"total_count":1}}"#)
    );
    let replacement = sample_password(11);
    let _ = exchange!(
        UpdateUser::request(ID, "report", &replacement)?,
        |r| r
            .alpha_instance(&db)
            .alpha_users(&before)
            .change(Change::UpdateUser),
        Patch,
        &format!("{path}/users/report"),
        Some(&format!(r#"{{"password":"{replacement}"}}"#)),
        &account
    );
    let role = UserRole::object()?
        .with(UserRole::ROLE, "read")?
        .with(UserRole::DATABASE, "orders")?;
    let roles = [&role];
    let _ = exchange!(
        SetUserRole::request(ID, "report", &roles)?,
        |r| r
            .alpha_instance(&db)
            .alpha_users(&before)
            .change(Change::ReplaceRoles {
                elevated: false,
                revoke_all: false
            }),
        Put,
        &format!("{path}/roles"),
        Some(r#"{"user_name":"report","roles":[{"role":"read","database":"orders"}]}"#),
        &account
    );
    let _ = exchange!(
        SetUserRole::request(ID, "report", &[])?,
        |r| r
            .alpha_instance(&db)
            .alpha_users(&before)
            .change(Change::ReplaceRoles {
                elevated: false,
                revoke_all: true
            }),
        Put,
        &format!("{path}/roles"),
        Some(r#"{"user_name":"report","roles":[]}"#),
        NEW
    );
    let _ = exchange!(
        DeleteUser::request(ID, "report")?,
        |r| r
            .alpha_instance(&db)
            .alpha_users(&before)
            .change(Change::DeleteUser),
        Delete,
        &format!("{path}/users/report"),
        Some("{}"),
        ""
    );
    Ok(())
}
