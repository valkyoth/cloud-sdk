use super::*;
use mq::Deployment as D;

pub(super) fn check(s: Subject<'_>, op: &str, v: &RabbitMqReview<'_>) -> Result<()> {
    match (op, v.change) {
        (mq::ListNodeTypes::ID | mq::GetDeployment::ID, Change::Observe) => Ok(()),
        (mq::ListVersions::ID, Change::Observe) => {
            if let Some(Part::Text(expected)) = s.query("version") {
                capacity::version(expected)?;
            }
            Ok(())
        }
        (mq::ListDeployments::ID, Change::Observe) => {
            owner(s)?;
            if let Some(Part::Text(filter)) = s.query("name") {
                name(filter)?;
            }
            tags(s)?;
            Ok(())
        }
        (mq::ListUsers::ID | mq::DownloadDeploymentCertificateAuthority::ID, Change::Observe) => {
            observed(
                v.current.ok_or(ContractError::Intent)?,
                s.account(),
                required(s, "deployment_id")?,
            )?;
            if let Some(Part::Text(filter)) = s.query("name") {
                username(filter)?;
            }
            Ok(())
        }
        (
            mq::CreateDeployment::ID,
            Change::Create {
                name: expected,
                admin,
                tags: approved,
                capacity,
                endpoints,
            },
        ) => {
            owner(s)?;
            name(expected)?;
            confirm(required(s, "name")? == expected)?;
            same_tags(tags(s)?.unwrap_or_default(), approved)?;
            user(s, "user_name", admin)?;
            capacity::create(s, capacity)?;
            endpoint::order(s, endpoints)
        }
        _ => {
            let current = v.current.ok_or(ContractError::Intent)?;
            let id = v.deployment.ok_or(ContractError::Intent)?;
            observed(current, s.account(), id)?;
            if op == mq::DeleteDeployment::ID {
                confirm(
                    current
                        .get(D::STATUS)?
                        .required()?
                        .inspect(|state| matches!(state, "ready" | "error"))?,
                )?;
            } else {
                current.provisioned()?;
            }
            change(s, op, v.change, current, id)
        }
    }
}

fn owner(s: Subject<'_>) -> Result<()> {
    // The shared Subject already checked any supplied selector against the
    // account. Never silently broaden project inventory to an organization.
    if s.account().project().is_some() {
        required(s, "project_id")?;
    } else if s.account().organization().is_some() {
        required(s, "organization_id")?;
    } else {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn observed(current: &View<'_, D>, account: AccountScope<'_>, id: &str) -> Result<()> {
    expect(current.get(D::REGION)?, Region::FrPar.as_str())?;
    expect(current.get(D::ID)?, id)?;
    expect(
        current.get(D::PROJECT_ID)?,
        account.project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    if let Some(org) = account.organization() {
        expect(current.get(D::ORGANIZATION_ID)?, org.as_str())?;
    }
    Ok(())
}

fn change(
    s: Subject<'_>,
    op: &str,
    action: Change<'_>,
    current: &View<'_, D>,
    deployment: &str,
) -> Result<()> {
    match (op, action) {
        (
            mq::UpdateDeployment::ID,
            Change::Edit {
                name: expected,
                tags: replacement,
            },
        ) => {
            if expected.is_none() && replacement.is_none() {
                return Err(ContractError::Missing);
            }
            match (s.get("name"), expected) {
                (Some(Part::Text(value)), Some(expected)) => {
                    name(value)?;
                    confirm(*value == expected)?;
                }
                (None, None) => {}
                _ => return Err(ContractError::Intent),
            }
            match (tags(s)?, replacement) {
                (Some(items), Some(desired)) => same_tags(items, desired),
                (None, None) => Ok(()),
                _ => Err(ContractError::Intent),
            }
        }
        (mq::DeleteDeployment::ID, Change::Delete { name }) => expect(current.get(D::NAME)?, name),
        (mq::UpgradeDeployment::ID, Change::Upgrade(capacity)) => {
            capacity::upgrade(s, capacity, current)
        }
        (mq::CreateUser::ID, Change::AddUser(selected))
        | (mq::UpdateUser::ID, Change::RotatePassword(selected)) => user(s, "username", selected),
        (
            mq::DeleteUser::ID,
            Change::RemoveUser {
                username: selected,
                retained,
            },
        ) => {
            username(selected)?;
            confirm(required(s, "username")? == selected)?;
            expect(retained.get(mq::User::REGION)?, Region::FrPar.as_str())?;
            expect(retained.get(mq::User::DEPLOYMENT_ID)?, deployment)?;
            confirm(
                retained
                    .get(mq::User::USERNAME)?
                    .required()?
                    .inspect(|other| other != selected)?,
            )
        }
        (mq::CreateEndpoint::ID, Change::AddEndpoint(access)) => endpoint::add(s, current, access),
        (mq::DeleteEndpoint::ID, Change::RemoveEndpoint { id, access }) => {
            uuid(id)?;
            confirm(required(s, "endpoint_id")? == id)?;
            endpoint::remove(s.account(), current, id, access)
        }
        _ => Err(ContractError::Intent),
    }
}

fn user(s: Subject<'_>, key: &str, selected: &str) -> Result<()> {
    username(selected)?;
    confirm(required(s, key)? == selected)?;
    credentials::password(required(s, "password")?)
}

fn same_tags(items: &[Part<'_>], expected: &[&str]) -> Result<()> {
    confirm(
        items.len() == expected.len()
            && items
                .iter()
                .zip(expected)
                .all(|(item, key)| item.text() == Ok(*key)),
    )
}

fn tags(s: Subject<'_>) -> Result<Option<&[Part<'_>]>> {
    let Some(part) = s.get("tags") else {
        return Ok(None);
    };
    let Part::Array(items) = part else {
        return Err(ContractError::Value);
    };
    if items.is_empty() && s.query("tags").is_some() {
        return Err(ContractError::Value);
    }
    if items.len() > 50 {
        return Err(ContractError::Limit);
    }
    for (index, item) in items.iter().enumerate() {
        let value = item.text()?;
        tag(value)?;
        if items.iter().take(index).any(|p| p.text() == Ok(value)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(Some(items))
}
