use super::*;
use HostingService as Service;
use cloud_sdk_sanitization::SecretBuffer;
use webhosting::v1::{
    control_panel::ListControlPanels, database as db, dns, free_domain as free, ftp_account as ftp,
    mail_account as mail, website as site,
};

mod accounts;
mod database;
mod decisions;
mod domains;
mod records;
mod websites;

pub use decisions::*;

/// One caller-provided UTF-8 service password. The complete input is cleared
/// on rejection or drop. Keep the guard alive through async dispatch. This is
/// neither a provider token nor a panel session.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::control::hosting::HostingPassword;
/// fn leak<'a>(p: HostingPassword<'a>) -> &'a str {
///     match p.expose() { Ok(v) => v, Err(_) => "" }
/// }
/// ```
pub struct HostingPassword<'a>(SecretBuffer<'a>);

impl<'a> HostingPassword<'a> {
    /// Borrow and guard the exact bytes; no normalization or fallback.
    pub fn new(input: &'a mut [u8]) -> Result<Self> {
        let guard = Self(SecretBuffer::new(input));
        password(guard.expose()?)?;
        Ok(guard)
    }

    /// Borrow the sensitive input for a typed password field. Do not copy it.
    pub fn expose(&self) -> Result<&str> {
        core::str::from_utf8(self.0.as_slice()).map_err(|_| ContractError::Value)
    }
}

impl core::fmt::Debug for HostingPassword<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("HostingPassword([redacted])")
    }
}

fn password(value: &str) -> Result<()> {
    label(value, 256)?;
    if value.chars().count() < 12 {
        return Err(ContractError::Value);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Area {
    Database,
    Account,
    Site,
    Domain,
    Catalog,
}

fn route(op: &str) -> Result<(Scope, Area)> {
    Ok(match op {
        db::ListDatabases::ID
        | db::ListDatabaseUsers::ID
        | db::CreateDatabase::ID
        | db::CreateDatabaseUser::ID
        | db::GetDatabase::ID
        | db::GetDatabaseUser::ID
        | db::ChangeDatabaseUserPassword::ID
        | db::AssignDatabaseUser::ID
        | db::UnassignDatabaseUser::ID
        | db::DeleteDatabase::ID
        | db::DeleteDatabaseUser::ID => (Scope::Existing, Area::Database),
        ftp::ListFtpAccounts::ID
        | ftp::CreateFtpAccount::ID
        | ftp::RemoveFtpAccount::ID
        | ftp::ChangeFtpAccountPassword::ID
        | mail::ListMailAccounts::ID
        | mail::CreateMailAccount::ID
        | mail::RemoveMailAccount::ID
        | mail::ChangeMailAccountPassword::ID => (Scope::Existing, Area::Account),
        site::ListWebsites::ID
        | site::CreateWebsite::ID
        | site::DeleteWebsite::ID
        | site::ResetWebsite::ID => (Scope::Existing, Area::Site),
        dns::GetDomain::ID
        | dns::SearchDomains::ID
        | dns::CheckUserOwnsDomain::ID
        | free::CheckFreeDomainAvailability::ID => (Scope::Project, Area::Domain),
        dns::GetDomainDnsRecords::ID | dns::SyncDomainDnsRecords::ID => {
            (Scope::Domain, Area::Domain)
        }
        free::ListFreeRootDomains::ID | ListControlPanels::ID => (Scope::Catalog, Area::Catalog),
        _ => return Err(ContractError::Route),
    })
}

pub(super) fn scope(op: &str) -> Result<Scope> {
    Ok(route(op)?.0)
}

fn decision<'a>(v: &HostingReview<'a>) -> Result<Service<'a>> {
    match v.change {
        Change::Service(action) => Ok(action),
        Change::Observe => Ok(Service::List),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, v: &HostingReview<'_>) -> Result<()> {
    let action = decision(v)?;
    match route(op)?.1 {
        Area::Database => database::request(s, op, v, action),
        Area::Account => accounts::request(s, op, v, action),
        Area::Site => websites::request(s, op, v, action),
        Area::Domain => domains::request(s, op, v, action),
        Area::Catalog => confirm(matches!(action, Service::List)),
    }
}

// These sub-APIs return metadata, never credentials. Also check extensions,
// including every item in a list; unknown fields otherwise stay protected.
fn metadata(s: Subject<'_>, data: &Value) -> Result<()> {
    match data.kind() {
        Json::Array => {
            for item in data.array()? {
                metadata(s, item)?;
            }
            Ok(())
        }
        Json::Object => {
            context(s, data)?;
            output::visit(data, |key, value| {
                if [
                    "password",
                    "password_b64",
                    "one_time_password",
                    "one_time_password_b64",
                    "token",
                    "session_url",
                    "secret",
                    "authorization",
                    "x-auth-token",
                ]
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
                {
                    return Err(ContractError::Value);
                }
                metadata(s, value)
            })
        }
        _ => Ok(()),
    }
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    data: &Value,
) -> Result<()> {
    metadata(s, data)?;
    let action = decision(v)?;
    match route(op)?.1 {
        Area::Database => database::response(s, op, v, action, data),
        Area::Account => accounts::response(s, op, v, action, data),
        Area::Site => websites::response(op, v, action, data),
        Area::Domain => domains::response(s, op, action, data),
        Area::Catalog if op == ListControlPanels::ID => {
            catalog::panels(data.required("control_panels")?.array()?)
        }
        Area::Catalog => strings(data.required("root_domains")?.array()?, 100, domain),
    }
}

fn strings(items: &[Value], max: usize, mut check: impl FnMut(&str) -> Result<()>) -> Result<()> {
    if items.len() > max {
        return Err(ContractError::Limit);
    }
    for (i, item) in items.iter().enumerate() {
        item.with_text(|name| {
            check(name)?;
            if items.iter().take(i).any(|p| equal(p, name).is_ok()) {
                return Err(ContractError::Duplicate);
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn matches(value: &str, expected: &str) -> Result<()> {
    if value == expected {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}
