use super::*;

fn user(username: &str, filter: Option<&str>) -> Result<()> {
    let local = if let Some((local, host)) = username.split_once('@') {
        email(username)?;
        if let Some(filter) = filter {
            matches(host, filter)?;
        }
        local
    } else {
        username
    };
    identifier(local)
}

fn mailbox(username: &str, host: &str) -> Result<()> {
    label(username, 64)?;
    domain(host)?;
    if username
        .len()
        .checked_add(host.len())
        .is_none_or(|len| len > 253)
        || username.starts_with('.')
        || username.ends_with('.')
        || username.contains("..")
        || !username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+'))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
) -> Result<()> {
    let owner = v.user.ok_or(ContractError::Intent)?;
    match (op, action) {
        (ftp::ListFtpAccounts::ID | mail::ListMailAccounts::ID, Service::List) => {
            confirm(s.query("domain").is_none())
        }
        (ftp::ListFtpAccounts::ID | mail::ListMailAccounts::ID, Service::Filter(target)) => {
            confirm(required(s, "domain")? == target.name)?;
            websites::associated(v, target)
        }
        (
            ftp::CreateFtpAccount::ID
            | ftp::RemoveFtpAccount::ID
            | ftp::ChangeFtpAccountPassword::ID,
            Service::Ftp {
                username,
                path,
                current,
            },
        ) => {
            user(username, None)?;
            let local = username.split('@').next().ok_or(ContractError::Value)?;
            confirm(!local.eq_ignore_ascii_case(owner))?;
            websites::directory(path, owner)?;
            confirm(required(s, "username")? == username)?;
            if op == ftp::CreateFtpAccount::ID {
                confirm(current.is_none() && required(s, "path")? == path)?;
                if let Some((_, name)) = username.split_once('@') {
                    websites::associated(
                        v,
                        HostingDomain {
                            name,
                            website: None,
                        },
                    )?;
                }
            } else {
                let current = current.ok_or(ContractError::Intent)?;
                expect(current.get(ftp::FtpAccount::USERNAME)?, username)?;
                expect(current.get(ftp::FtpAccount::PATH)?, path)?;
            }
            if op == ftp::RemoveFtpAccount::ID {
                v.unprotected()
            } else {
                password(required(s, "password")?)
            }
        }
        (
            mail::CreateMailAccount::ID
            | mail::ChangeMailAccountPassword::ID
            | mail::RemoveMailAccount::ID,
            Service::Mail {
                domain,
                username,
                current,
            },
        ) => {
            mailbox(username, domain.name)?;
            websites::associated(v, domain)?;
            confirm(required(s, "domain")? == domain.name && required(s, "username")? == username)?;
            if op == mail::CreateMailAccount::ID {
                confirm(current.is_none())?;
            } else {
                let current = current.ok_or(ContractError::Intent)?;
                expect(current.get(mail::MailAccount::USERNAME)?, username)?;
                expect(current.get(mail::MailAccount::DOMAIN)?, domain.name)?;
            }
            if op == mail::RemoveMailAccount::ID {
                v.unprotected()
            } else {
                password(required(s, "password")?)
            }
        }
        _ => Err(ContractError::Intent),
    }
}

fn account(data: &Value, owner: &str, host: Option<&str>, ftp: bool) -> Result<()> {
    data.required("username")?.with_text(|name| -> Result<()> {
        if ftp {
            user(name, host)?;
            data.required("path")?.with_text(|path| {
                // A main account can appear in inventory, but is never a
                // service account that these operations may rotate or remove.
                if name == owner && path.strip_prefix("/home/") == Some(owner) {
                    Ok(())
                } else {
                    websites::directory(path, owner)
                }
            })??;
        } else {
            let item = data.required("domain")?;
            if let Some(host) = host {
                equal(item, host)?;
            }
            item.with_text(|domain| mailbox(name, domain))??;
        }
        Ok(())
    })?
}

fn same(a: &Value, b: &Value, field: &str) -> Result<bool> {
    let b = b.required(field)?;
    Ok(a.required(field)?
        .with_text(|v| b.with_text(|u| v.eq_ignore_ascii_case(u)))??)
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
    data: &Value,
) -> Result<()> {
    let owner = v.user.ok_or(ContractError::Intent)?;
    match op {
        ftp::ListFtpAccounts::ID | mail::ListMailAccounts::ID => {
            let ftp = op == ftp::ListFtpAccounts::ID;
            let host = s.query("domain").map(Part::text).transpose()?;
            let items = data
                .required(if ftp { "ftp_accounts" } else { "mail_accounts" })?
                .array()?;
            if items.len() > 100 {
                return Err(ContractError::Limit);
            }
            for (i, item) in items.iter().enumerate() {
                account(item, owner, host, ftp)?;
                for other in items.iter().take(i) {
                    if same(item, other, "username")? && (ftp || same(item, other, "domain")?) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            Ok(())
        }
        _ => match action {
            Service::Mail {
                domain, username, ..
            } => {
                account(data, owner, Some(domain.name), false)?;
                equal(data.required("username")?, username)
            }
            Service::Ftp { username, path, .. } => {
                account(data, owner, None, true)?;
                equal(data.required("username")?, username)?;
                equal(data.required("path")?, path)
            }
            _ => Err(ContractError::Route),
        },
    }
}
