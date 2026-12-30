use super::*;
use db::{
    AssignDatabaseUser as Assign, ChangeDatabaseUserPassword as Rotate, CreateDatabase as Create,
    CreateDatabaseRequestUser as Nested, CreateDatabaseUser as Add, DeleteDatabase as DropDatabase,
    DeleteDatabaseUser as DropUser, GetDatabase as Get, GetDatabaseUser as User,
    ListDatabaseUsers as Users, ListDatabases as List, UnassignDatabaseUser as Revoke,
};

const NAME: &str = "owner_inventory";
const LOGIN: &str = "owner_editor";
const DB: &str = r#"{"database_name":"owner_inventory","users":[]}"#;
const LINKED: &str = r#"{"database_name":"owner_inventory","users":["owner_editor"]}"#;
const EMPTY: &str = r#"{"username":"owner_editor","databases":[]}"#;
const BEFORE: &str = r#"{"username":"owner_editor","databases":["owner_orders"]}"#;
const AFTER: &str = r#"{"username":"owner_editor","databases":["owner_inventory","owner_orders"]}"#;

fn user(current: &View<'_, api::Hosting>, body: &str) -> Result<ControlResponse<User>> {
    Ok(
        sensitive(&manage::<User>(current, Service::DatabaseUser(LOGIN))).exchange(
            User::request(HOST, LOGIN)?,
            Method::Get,
            &format!("{BASE}/hostings/{HOST}/databases-users/{LOGIN}"),
            None,
            body,
        ),
    )
}

fn database(current: &View<'_, api::Hosting>, body: &str) -> Result<ControlResponse<Get>> {
    Ok(
        sensitive(&manage::<Get>(current, Service::Database(NAME))).exchange(
            Get::request(HOST, NAME)?,
            Method::Get,
            &format!("{BASE}/hostings/{HOST}/databases/{NAME}"),
            None,
            body,
        ),
    )
}

#[test]
fn separate_lists_parent_checks_and_access_graph() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let host = format!("{BASE}/hostings/{HOST}");
    let query = || {
        List::request(HOST)?
            .with(List::ORDER_BY, "database_name_desc")?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 2)
    };
    let list = selected::<List>(&current, Change::Observe);
    cx(&list).rejects(&query()?, Denied);
    let case = sensitive(&list);
    one(&case.exchange(
        query()?,
        Method::Get,
        &format!("{host}/databases?page=1&page_size=2&order_by=database_name_desc"),
        None,
        &page("databases", LINKED),
    ));
    let users = selected::<Users>(&current, Change::Observe);
    let req = || {
        Users::request(HOST)?
            .with(Users::PAGE, 1)?
            .with(Users::PAGE_SIZE, 10)?
            .with(Users::ORDER_BY, "username_asc")
    };
    one(&sensitive(&users).exchange(
        req()?,
        Method::Get,
        &format!("{host}/database-users?page=1&page_size=10&order_by=username_asc"),
        None,
        &page("users", AFTER),
    ));
    sensitive(&users).rejects(&query()?, Denied);
    case.rejects(&List::request(OTHER)?, Scope);
    sensitive(&review::<List>(Some(HOST))).rejects(&query()?, Denied);
    let wrong = list.current(&current, "different");
    sensitive(&wrong).rejects(&query()?, Scope);
    for (row, error) in [
        (format!("{DB},{LINKED}"), Duplicate),
        (LINKED.replace(LOGIN, "other_editor"), Scope),
        (
            LINKED.replace(LOGIN, r#"owner_editor","owner_editor"#),
            Duplicate,
        ),
        (DB.replace("[]", "null"), Value),
        (
            DB.replacen('{', &format!(r#"{{"hosting_id":"{OTHER}","#), 1),
            Scope,
        ),
        (
            LINKED.replacen('{', &format!(r#"{{"project_id":"{OTHER}","#), 1),
            Scope,
        ),
        (
            LINKED.replacen('{', r#"{"extension":{"password":"dummy"},"#, 1),
            Value,
        ),
    ] {
        bad(case, query()?, &page("databases", &row), error);
    }
    bad(
        sensitive(&users),
        req()?,
        &page("users", &format!("{EMPTY},{BEFORE}")),
        Duplicate,
    );
    let user = manage::<User>(&current, Service::DatabaseUser(LOGIN));
    sensitive(&user).rejects(&User::request(HOST, "owner_other")?, Denied);
    bad(
        sensitive(&user),
        User::request(HOST, LOGIN)?,
        &EMPTY.replace(LOGIN, "owner_other"),
        Scope,
    );
    Ok(())
}

#[test]
fn exact_grant_and_revocation_without_other_privilege_changes() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let observed = user(&current, BEFORE)?;
    let previous = observed.data()?;
    let source = database(&current, DB)?;
    let resource = source.data()?;
    let edge = HostingAccess {
        database: NAME,
        username: LOGIN,
        user: &previous,
        resource: &resource,
    };
    let grant = manage::<Assign>(&current, Service::Access(edge));
    let case = sensitive(&grant);
    let base = format!("{BASE}/hostings/{HOST}/databases/{NAME}");
    let req = || Assign::request(HOST, NAME, LOGIN);
    let body = r#"{"username":"owner_editor"}"#;
    let reply = case.exchange(
        req()?,
        Method::Post,
        &format!("{base}/assign-user"),
        Some(body),
        AFTER,
    );
    let new = reply.data()?;
    let linked_db = database(&current, LINKED)?;
    let linked = linked_db.data()?;
    let updated = HostingAccess {
        user: &new,
        resource: &linked,
        ..edge
    };
    let revoke = manage::<Revoke>(&current, Service::Access(updated));
    let result = cx(&revoke).exchange(
        Revoke::request(HOST, NAME, LOGIN)?,
        Method::Post,
        &format!("{base}/unassign-user"),
        Some(body),
        BEFORE,
    );
    assert_eq!(
        result
            .data()?
            .get(db::DatabaseUser::DATABASES)?
            .required()?
            .len(),
        1
    );
    cx(&grant).rejects(&req()?, Denied);
    case.rejects(&Assign::request(HOST, "owner_other", LOGIN)?, Denied);
    case.rejects(&Assign::request(HOST, NAME, "owner_guest")?, Denied);
    for conflict in [
        updated,
        HostingAccess { user: &new, ..edge },
        HostingAccess {
            resource: &linked,
            ..edge
        },
    ] {
        sensitive(&grant.service(Service::Access(conflict))).rejects(&req()?, Denied);
    }
    for body in [
        AFTER.replace("owner_orders", "owner_other"),
        BEFORE.into(),
        AFTER.replace(NAME, "owner_other"),
    ] {
        bad(case, req()?, &body, Scope);
    }
    cx(&revoke.service(Service::Access(edge)))
        .rejects(&Revoke::request(HOST, NAME, LOGIN)?, Denied);
    bad(
        cx(&revoke),
        Revoke::request(HOST, NAME, LOGIN)?,
        &BEFORE.replace("owner_orders", NAME),
        Scope,
    );
    Ok(())
}

#[test]
fn creation_checks_final_prefixed_names_and_optional_grants() -> Result<()> {
    use HostingGrant as Grant;
    let source = get(&active())?;
    let current = source.data()?;
    let path = format!("{BASE}/hostings/{HOST}/databases");
    let empty = manage::<Create>(&current, Service::CreateDatabase(NAME, Grant::None));
    let _ = sensitive(&empty).exchange(
        Create::request(HOST, NAME)?,
        Method::Post,
        &path,
        Some(r#"{"database_name":"owner_inventory"}"#),
        DB,
    );
    let account = user(&current, BEFORE)?;
    let observed = account.data()?;
    let existing = empty.service(Service::CreateDatabase(
        NAME,
        Grant::Existing(LOGIN, &observed),
    ));
    let item = || Create::request(HOST, "inventory");
    let req = || item()?.with(Create::EXISTING_USERNAME, LOGIN);
    let _ = sensitive(&existing).exchange(
        req()?,
        Method::Post,
        &path,
        Some(r#"{"database_name":"inventory","existing_username":"owner_editor"}"#),
        LINKED,
    );
    let new = empty.service(Service::CreateDatabase(NAME, Grant::New(LOGIN)));
    let password = sample_password(12);
    let body = format!(
        r#"{{"database_name":"inventory","new_user":{{"username":"editor","password":"{password}"}}}}"#
    );
    let mut bytes = password.into_bytes();
    {
        let guard = HostingPassword::new(&mut bytes)?;
        let nested = Nested::object()?
            .with(Nested::USERNAME, "editor")?
            .with(Nested::PASSWORD, guard.expose()?)?;
        let req = item()?.with(Create::NEW_USER, &nested)?;
        assert_eq!(format!("{req:?}"), "Record([redacted])");
        assert_eq!(format!("{guard:?}"), "HostingPassword([redacted])");
        let _ = sensitive(&new).exchange(req, Method::Post, &path, Some(&body), LINKED);
        sensitive(&new).rejects(
            &item()?
                .with(Create::NEW_USER, &nested)?
                .with(Create::EXISTING_USERNAME, LOGIN)?,
            Combination,
        );
    }
    assert!(bytes.iter().all(|b| *b == 0));
    let nested = Nested::object()?.with(Nested::USERNAME, "editor")?;
    sensitive(&new).rejects(&item()?.with(Create::NEW_USER, &nested)?, Missing);
    let short = format!("{} {}", sample_password(3), sample_password(5));
    let nested = nested.with(Nested::PASSWORD, &short)?;
    sensitive(&new).rejects(&item()?.with(Create::NEW_USER, &nested)?, Value);
    sensitive(&new).rejects(&req()?, Denied);
    sensitive(&empty).rejects(&item()?.with_null(Create::EXISTING_USERNAME)?, Denied);
    sensitive(&existing).rejects(&item()?, Denied);
    sensitive(&existing).rejects(
        &item()?.with(Create::EXISTING_USERNAME, "owner_else")?,
        Denied,
    );
    sensitive(&empty).rejects(&Create::request(HOST, "other_inventory")?, Denied);
    sensitive(&empty).rejects(&Create::request(HOST, "not.allowed")?, Value);
    let name = "a".repeat(59);
    let full = format!("owner_{name}");
    sensitive(&empty.service(Service::CreateDatabase(&full, Grant::None)))
        .rejects(&Create::request(HOST, &name)?, Limit);
    bad(sensitive(&empty), item()?, LINKED, Scope);
    bad(sensitive(&existing), req()?, DB, Scope);
    bad(
        sensitive(&existing),
        req()?,
        &LINKED.replace(LOGIN, "owner_other"),
        Scope,
    );
    Ok(())
}

#[test]
fn creation_rotation_and_dependency_checked_deletes() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let base = format!("{BASE}/hostings/{HOST}");
    let add = manage::<Add>(&current, Service::DatabaseUser(LOGIN));
    let password = sample_password(12);
    let _ = sensitive(&add).exchange(
        Add::request(HOST, "editor", &password)?,
        Method::Post,
        &format!("{base}/databases-users"),
        Some(&format!(
            r#"{{"username":"editor","password":"{password}"}}"#
        )),
        EMPTY,
    );
    let name = format!("owner_{}", "a".repeat(27));
    sensitive(&add.service(Service::DatabaseUser(&name)))
        .rejects(&Add::request(HOST, &name, &password)?, Limit);
    let short = sample_password(3);
    sensitive(&add).rejects(&Add::request(HOST, "owner_editor", &short)?, Value);
    bad(
        sensitive(&add),
        Add::request(HOST, LOGIN, &password)?,
        BEFORE,
        Scope,
    );
    let account = user(&current, BEFORE)?;
    let account = account.data()?;
    let rotate = manage::<Rotate>(&current, Service::ManageUser(LOGIN, &account));
    let req = || Rotate::request(HOST, LOGIN, &password);
    let _ = sensitive(&rotate).exchange(
        req()?,
        Method::Post,
        &format!("{base}/databases-users/{LOGIN}/change-password"),
        Some(&format!(r#"{{"password":"{password}"}}"#)),
        BEFORE,
    );
    bad(sensitive(&rotate), req()?, AFTER, Scope);
    bad(
        sensitive(&rotate),
        req()?,
        &BEFORE.replace("owner_orders", "owner_new"),
        Scope,
    );
    let old = user(&current, EMPTY)?;
    let old = old.data()?;
    let drop = manage::<DropUser>(&current, Service::ManageUser(LOGIN, &old));
    let _ = cx(&drop).exchange(
        DropUser::request(HOST, LOGIN)?,
        Method::Delete,
        &format!("{base}/database-users/{LOGIN}"),
        None,
        EMPTY,
    );
    cx(&drop.service(Service::ManageUser(LOGIN, &account)))
        .rejects(&DropUser::request(HOST, LOGIN)?, Denied);
    let used = database(&current, LINKED)?;
    let free = database(&current, DB)?;
    let used = used.data()?;
    let free = free.data()?;
    let del = manage::<DropDatabase>(&current, Service::DeleteDatabase(NAME, &free));
    let _ = cx(&del).exchange(
        DropDatabase::request(HOST, NAME)?,
        Method::Delete,
        &format!("{base}/databases/{NAME}"),
        None,
        DB,
    );
    cx(&del.service(Service::DeleteDatabase(NAME, &used)))
        .rejects(&DropDatabase::request(HOST, NAME)?, Denied);
    bad(cx(&del), DropDatabase::request(HOST, NAME)?, LINKED, Scope);
    Ok(())
}

#[test]
fn no_cpanel_prefix_inference_for_plesk_or_unknown_panels() -> Result<()> {
    let source = get(&active().replace("cpanel", "plesk"))?;
    let current = source.data()?;
    let action = manage::<Create>(
        &current,
        Service::CreateDatabase("inventory", HostingGrant::None),
    );
    let _ = sensitive(&action).exchange(
        Create::request(HOST, "inventory")?,
        Method::Post,
        &format!("{BASE}/hostings/{HOST}/databases"),
        Some(r#"{"database_name":"inventory"}"#),
        &DB.replace(NAME, "inventory"),
    );
    sensitive(&action.service(Service::CreateDatabase(NAME, HostingGrant::None)))
        .rejects(&Create::request(HOST, "inventory")?, Scope);
    let list = selected::<List>(&current, Change::Observe);
    one(&sensitive(&list).exchange(
        List::request(HOST)?,
        Method::Get,
        &format!("{BASE}/hostings/{HOST}/databases"),
        None,
        &page("databases", DB),
    ));
    let source = get(&active().replace("cpanel", "future"))?;
    sensitive(&action.current(&source.data()?, USER))
        .rejects(&Create::request(HOST, "inventory")?, Denied);
    Ok(())
}
