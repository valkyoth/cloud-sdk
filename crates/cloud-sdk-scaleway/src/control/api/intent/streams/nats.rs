use super::*;
use StreamAction::*;

fn metadata(
    s: Subject<'_>,
    account: ResourceId<'_>,
    item: &View<'_, n::NatsCredentials>,
) -> Result<()> {
    let location = region(s)?;
    if !item
        .get(n::NatsCredentials::REGION)?
        .required()?
        .inspect(|v| v == location.as_str())?
        || !item
            .get(n::NatsCredentials::NATS_ACCOUNT_ID)?
            .required()?
            .inspect(|v| v == account.as_str())?
    {
        return Err(ContractError::Scope);
    }
    if !matches!(item.get(n::NatsCredentials::CREDENTIALS)?, Presence::Absent) {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, action: StreamAction<'_>) -> Result<()> {
    if let Some(name) = text(s, "name")? {
        label(name, 255)?;
    }
    let account = |key: ResourceId<'_>| bind(s, "nats_account_id", key.as_str());
    match (op, action) {
        ("ListNatsAccounts", Inventory) => Ok(()),
        ("CreateNatsAccount", CreateNats { name, storage }) => {
            storage.total_bytes()?;
            bind(s, "name", name)
        }
        ("GetNatsAccount" | "ListNatsCredentials", NatsAccount(id))
        | ("DeleteNatsAccount", DestroyNats(id)) => account(id),
        ("UpdateNatsAccount", RenameNats { account: key, name })
        | ("CreateNatsCredentials", GrantFullAccess { account: key, name }) => {
            account(key)?;
            bind(s, "name", name)
        }
        (
            "GetNatsCredentials",
            NatsCredential {
                account,
                credential,
            },
        )
        | (
            "DeleteNatsCredentials",
            Revoke {
                account,
                credential,
                ..
            },
        ) => {
            if account == credential {
                return Err(ContractError::Scope);
            }
            bind(s, "nats_credentials_id", credential.as_str())?;
            if let Revoke {
                observed,
                replacement,
                ..
            } = action
            {
                metadata(s, account, observed)?;
                if !observed
                    .get(n::NatsCredentials::ID)?
                    .required()?
                    .inspect(|v| v == credential.as_str())?
                {
                    return Err(ContractError::Scope);
                }
                if let Some(next) = replacement {
                    metadata(s, account, next)?;
                    if next
                        .get(n::NatsCredentials::ID)?
                        .required()?
                        .inspect(|v| v == credential.as_str())?
                    {
                        return Err(ContractError::Intent);
                    }
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    choice: StreamAction<'_>,
) -> Result<()> {
    if data.get("content")?.is_some()
        || op != "CreateNatsCredentials" && data.get("credentials")?.is_some()
    {
        return Err(ContractError::Value);
    }
    match op {
        "ListNatsAccounts" => page(data, "nats_accounts", "id", |item| account(s, item)),
        "CreateNatsAccount" | "GetNatsAccount" | "UpdateNatsAccount" => account(s, data),
        "ListNatsCredentials" => page(data, "nats_credentials", "id", |item| {
            credential(s, item, choice)
        }),
        "GetNatsCredentials" | "CreateNatsCredentials" => credential(s, data, choice),
        _ => Err(ContractError::Route),
    }
}

fn resource(s: Subject<'_>, item: &Value, key: &str) -> Result<()> {
    scope(s, item, true)?;
    let actual = item.required("id")?;
    actual.with_text(id)??;
    if let Some(expected) = s.path(key) {
        echo(actual, expected)?;
    }
    let name = item.required("name")?;
    name.with_text(|v| label(v, 255))??;
    if let Some(expected) = s.get("name") {
        echo(name, expected)?;
    }
    if item.get("content")?.is_some() {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn account(s: Subject<'_>, item: &Value) -> Result<()> {
    resource(s, item, "nats_account_id")?;
    item.required("project_id")?;
    if item.get("credentials")?.is_some() {
        return Err(ContractError::Value);
    }
    item.required("endpoint")?
        .with_text(|v| networks::nats(v, region(s)?))?
}

fn credential(s: Subject<'_>, item: &Value, choice: StreamAction<'_>) -> Result<()> {
    resource(s, item, "nats_credentials_id")?;
    let account = match choice {
        NatsCredential { account, .. } | NatsAccount(account) | GrantFullAccess { account, .. } => {
            account
        }
        _ => return Err(ContractError::Intent),
    };
    equal(item.required("nats_account_id")?, account.as_str())?;
    if item.required("id")?.with_text(|v| v == account.as_str())? {
        return Err(ContractError::Scope);
    }
    if let Some(value) = item.get("checksum")? {
        value.with_text(|s| label(s, 256))??;
    }
    if matches!(choice, GrantFullAccess { .. }) {
        files::credential(item.required("credentials")?)
    } else if item.get("credentials")?.is_some() {
        // The metadata reads can never stand in for credential issuance.
        Err(ContractError::Value)
    } else {
        Ok(())
    }
}
