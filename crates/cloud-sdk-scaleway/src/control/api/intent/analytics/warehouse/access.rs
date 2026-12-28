use super::*;

pub(super) fn password(value: &str) -> Result<()> {
    text(value, 128)?;
    valid(value.len() >= 12 && value.trim() == value)
}

fn identifier(value: &str) -> Result<()> {
    text(value, 64)?;
    valid(
        value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
    )
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Action<'_>) -> Result<()> {
    let name = required(s, "name")?;
    identifier(name)?;
    let (parent, expected) = match (op, review) {
        ("CreateDatabase", Action::CreateDatabase(parent, name))
        | ("DeleteDatabase", Action::DeleteDatabase(parent, name)) => {
            valid(!matches!(name, "system" | "information_schema" | "default"))?;
            (parent, name)
        }
        ("CreateUser", Action::CreateUser(parent, name, admin)) => {
            confirm(flag(s, "is_admin")? == Some(admin))?;
            password(required(s, "password")?)?;
            (parent, name)
        }
        (
            "UpdateUser",
            Action::UpdateUser {
                deployment,
                name,
                rotate,
                admin,
            },
        ) => {
            confirm(rotate == s.get("password").is_some() && flag(s, "is_admin")? == admin)?;
            if rotate {
                password(required(s, "password")?)?;
            }
            (deployment, name)
        }
        ("DeleteUser", Action::DeleteUser(parent, name)) => (parent, name),
        _ => return Err(ContractError::Intent),
    };
    target(s, "deployment_id", parent.id)?;
    confirm(name == expected && parent.state == State::Ready)
}

pub(super) fn response(s: Subject<'_>, data: &Value, user: bool) -> Result<()> {
    let key = data.required("name")?;
    key.with_text(identifier)??;
    response::resource(s, data, if user { "users" } else { "databases" }, key)?;
    response::returned(s, data, "deployment_id")?;
    response::returned(s, data, "name")?;
    if user {
        data.required("is_admin")?.boolean()?;
        response::returned(s, data, "is_admin")?;
    }
    Ok(())
}
