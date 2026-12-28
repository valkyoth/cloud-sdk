use super::*;
use db::{Database as Db, DatabaseUser as User};

const MAX_GRANTS: usize = 128;

#[derive(Clone, Copy)]
enum Name {
    Database,
    User,
}

impl Name {
    fn key(self) -> &'static str {
        match self {
            Self::Database => "database_name",
            Self::User => "username",
        }
    }

    fn check(self, v: &HostingReview<'_>, value: &str) -> Result<()> {
        label(
            value,
            match self {
                Self::Database => 64,
                Self::User => 32,
            },
        )?;
        let owner = v.user.ok_or(ContractError::Intent)?;
        let panel = v
            .plan()?
            .get(api::Hosting::PLATFORM)?
            .required()?
            .get(api::Platform::CONTROL_PANEL)?
            .required()?;
        let cpanel = panel
            .get(api::PlatformControlPanel::NAME)?
            .required()?
            .inspect(|s| match s {
                "cpanel" => Ok(true),
                "plesk" | "wordpress" => Ok(false),
                _ => Err(ContractError::Intent),
            })??;
        let local = if cpanel {
            value
                .strip_prefix(owner)
                .and_then(|v| v.strip_prefix('_'))
                .ok_or(ContractError::Scope)?
        } else if matches!(self, Self::Database)
            && let Some((prefix, suffix)) = value.split_once('_')
        {
            if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(ContractError::Value);
            }
            suffix
        } else {
            value
        };
        if local.is_empty()
            || !local.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'-' || matches!(self, Self::User) && b == b'_'
            })
        {
            return Err(ContractError::Value);
        }
        if matches!(self, Self::User) {
            confirm(!owner.eq_ignore_ascii_case(value))?;
        }
        Ok(())
    }

    fn exact(self, s: Subject<'_>, v: &HostingReview<'_>, target: &str) -> Result<()> {
        self.check(v, target)?;
        confirm(required(s, self.key())? == target)
    }

    // Only creation allows cPanel to add the main username and underscore.
    fn creation(self, s: Subject<'_>, v: &HostingReview<'_>, target: &str) -> Result<()> {
        self.check(v, target)?;
        let name = required(s, self.key())?;
        if name == target {
            return Ok(());
        }
        let platform = v.plan()?.get(api::Hosting::PLATFORM)?.required()?;
        let panel = platform.get(api::Platform::CONTROL_PANEL)?.required()?;
        expect(panel.get(api::PlatformControlPanel::NAME)?, "cpanel")?;
        let owner = v.user.ok_or(ContractError::Intent)?;
        let suffix = |x: &str| x.strip_prefix(owner).is_some_and(|s| s.starts_with('_'));
        confirm(
            !suffix(name)
                && target.strip_prefix(owner).and_then(|s| s.strip_prefix('_')) == Some(name),
        )
    }
}

fn includes(items: &List<'_, Text>, value: &str) -> Result<bool> {
    for name in items.iter() {
        if name?.inspect(|s| s == value)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn create(
    s: Subject<'_>,
    v: &HostingReview<'_>,
    name: &str,
    grant: HostingGrant<'_>,
) -> Result<()> {
    Name::Database.creation(s, v, name)?;
    match (grant, s.get("new_user"), s.get("existing_username")) {
        (HostingGrant::None, None, None) => Ok(()),
        (HostingGrant::New(user), Some(item), None) => {
            let item = object(s, item)?;
            Name::User.creation(item, v, user)?;
            password(required(item, "password")?)
        }
        (HostingGrant::Existing(user, view), None, Some(part)) => {
            Name::User.check(v, user)?;
            confirm(part.text()? == user)?;
            expect(view.get(User::USERNAME)?, user)?;
            let previous = view.get(User::DATABASES)?.required()?;
            confirm(previous.len() < MAX_GRANTS && !includes(&previous, name)?)
        }
        _ => Err(ContractError::Intent),
    }
}

fn membership(
    s: Subject<'_>,
    v: &HostingReview<'_>,
    edge: HostingAccess<'_>,
    revoke: bool,
) -> Result<()> {
    Name::User.exact(s, v, edge.username)?;
    Name::Database.exact(s, v, edge.database)?;
    expect(edge.resource.get(Db::DATABASE_NAME)?, edge.database)?;
    expect(edge.user.get(User::USERNAME)?, edge.username)?;
    let users = edge.resource.get(Db::USERS)?.required()?;
    let dbs = edge.user.get(User::DATABASES)?.required()?;
    confirm(
        includes(&users, edge.username)? == revoke && includes(&dbs, edge.database)? == revoke,
    )?;
    if revoke {
        v.unprotected()
    } else {
        confirm(users.len() < MAX_GRANTS && dbs.len() < MAX_GRANTS)
    }
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
) -> Result<()> {
    match (op, action) {
        (db::ListDatabases::ID | db::ListDatabaseUsers::ID, Service::List) => Ok(()),
        (db::GetDatabase::ID, Service::Database(name)) => Name::Database.exact(s, v, name),
        (db::GetDatabaseUser::ID, Service::DatabaseUser(name)) => Name::User.exact(s, v, name),
        (db::CreateDatabase::ID, Service::CreateDatabase(name, grant)) => create(s, v, name, grant),
        (db::CreateDatabaseUser::ID, Service::DatabaseUser(name)) => {
            Name::User.creation(s, v, name)?;
            password(required(s, "password")?)
        }
        (db::AssignDatabaseUser::ID | db::UnassignDatabaseUser::ID, Service::Access(edge)) => {
            membership(s, v, edge, op == db::UnassignDatabaseUser::ID)
        }
        (db::DeleteDatabase::ID, Service::DeleteDatabase(name, view)) => {
            v.unprotected()?;
            Name::Database.exact(s, v, name)?;
            expect(view.get(Db::DATABASE_NAME)?, name)?;
            confirm(view.get(Db::USERS)?.required()?.is_empty())
        }
        (
            db::ChangeDatabaseUserPassword::ID | db::DeleteDatabaseUser::ID,
            Service::ManageUser(name, view),
        ) => {
            Name::User.exact(s, v, name)?;
            expect(view.get(User::USERNAME)?, name)?;
            let current = view.get(User::DATABASES)?.required()?;
            if op == db::DeleteDatabaseUser::ID {
                v.unprotected()?;
                confirm(current.is_empty())
            } else {
                password(required(s, "password")?)
            }
        }
        _ => Err(ContractError::Intent),
    }
}

fn row<'a>(item: &'a Value, v: &HostingReview<'_>, kind: Name) -> Result<&'a [Value]> {
    item.required(kind.key())?
        .with_text(|value| kind.check(v, value))??;
    let (key, related) = match kind {
        Name::Database => ("users", Name::User),
        Name::User => ("databases", Name::Database),
    };
    let grants = item.required(key)?.array()?;
    strings(grants, MAX_GRANTS, |value| related.check(v, value))?;
    Ok(grants)
}

fn list(data: &Value, v: &HostingReview<'_>, key: &str, kind: Name) -> Result<()> {
    let rows = data.required(key)?.array()?;
    unique(rows, kind.key(), 100)?;
    for item in rows {
        row(item, v, kind)?;
    }
    Ok(())
}

// The decoded set is unique. Check cardinality and every member to reject
// a missing revocation, an extra grant or a silent removal during rotation.
fn reconcile(now: &[Value], old: &View<'_, User>, edge: Option<(&str, bool)>) -> Result<()> {
    let previous = old.get(User::DATABASES)?.required()?;
    let count = match edge {
        None => Some(previous.len()),
        Some((_, true)) => previous.len().checked_add(1),
        Some((_, false)) => previous.len().checked_sub(1),
    };
    if count != Some(now.len()) {
        return Err(ContractError::Scope);
    }
    for value in now {
        let authorized = value.with_text(|name| match edge {
            Some((target, add)) if name == target => Ok(add),
            _ => includes(&previous, name),
        })??;
        if !authorized {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
    data: &Value,
) -> Result<()> {
    match op {
        db::ListDatabases::ID => return list(data, v, "databases", Name::Database),
        db::ListDatabaseUsers::ID => return list(data, v, "users", Name::User),
        _ => {}
    }
    let kind = match op {
        db::GetDatabase::ID | db::DeleteDatabase::ID | db::CreateDatabase::ID => Name::Database,
        _ => Name::User,
    };
    let grants = row(data, v, kind)?;
    let expected = match action {
        Service::CreateDatabase(name, _) | Service::DatabaseUser(name) => name,
        _ => required(s, kind.key())?,
    };
    equal(data.required(kind.key())?, expected)?;
    match (op, action) {
        (db::GetDatabase::ID | db::GetDatabaseUser::ID, _) => Ok(()),
        (
            db::CreateDatabase::ID,
            Service::CreateDatabase(_, HostingGrant::New(user) | HostingGrant::Existing(user, _)),
        ) => {
            let [value] = grants else {
                return Err(ContractError::Scope);
            };
            equal(value, user)
        }
        (db::AssignDatabaseUser::ID | db::UnassignDatabaseUser::ID, Service::Access(edge)) => {
            reconcile(
                grants,
                edge.user,
                Some((edge.database, op == db::AssignDatabaseUser::ID)),
            )
        }
        (db::ChangeDatabaseUserPassword::ID, Service::ManageUser(_, user)) => {
            reconcile(grants, user, None)
        }
        (
            db::DeleteDatabase::ID
            | db::DeleteDatabaseUser::ID
            | db::CreateDatabaseUser::ID
            | db::CreateDatabase::ID,
            _,
        ) => {
            if grants.is_empty() {
                Ok(())
            } else {
                Err(ContractError::Scope)
            }
        }
        _ => Err(ContractError::Route),
    }
}
