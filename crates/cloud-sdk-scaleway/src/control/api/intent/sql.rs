//! Serverless SQL control plane. Returned endpoints and export links are inert.
use super::*;
use crate::identity::{Region, ResourceId, Srn};

mod result;

/// An independent decision for one Serverless SQL mutation. The IDs and
/// resulting limits come from the operator's reviewed plan, not a response
/// that the SDK acts on automatically. This does not replace a cost permit.
#[derive(Clone, Copy)]
pub enum SqlReview<'a> {
    /// Create an isolated database, optionally from a specific backup.
    Create {
        /// Exact project scope, including the organization when specified.
        account: AccountScope<'a>,
        /// Region in which the database may be created.
        region: Region,
        /// Requested major version, or explicit approval of the provider default.
        version: Option<&'a str>,
        /// Database name approved in this project.
        name: &'a str,
        /// Reviewed CPU floor, including zero for idle suspension.
        minimum: u32,
        /// Reviewed CPU ceiling.
        maximum: u32,
        /// Exact backup, or no backup for a fresh database.
        source: Option<&'a str>,
    },
    /// Approve new autoscaling bounds. For a one-field PATCH supply
    /// the independently verified unchanged boundary as well.
    Scale {
        /// Database UUID.
        database: &'a str,
        /// Resulting CPU floor.
        minimum: u32,
        /// Resulting CPU ceiling.
        maximum: u32,
    },
    /// Export a backup; the resulting link must remain confidential.
    Export {
        /// Backup UUID.
        backup: &'a str,
        /// Owner database UUID recorded in the backup.
        database: &'a str,
    },
    /// Replace the target data with the selected backup.
    Restore {
        /// Target database UUID.
        database: &'a str,
        /// Approved source backup UUID.
        backup: &'a str,
    },
    /// Permanently delete exactly this database.
    Delete(&'a str),
}

impl<'a> Intent<'a> {
    /// Bind one reviewed SQL operation; a subsequent product review replaces it.
    pub const fn serverless_sql(mut self, review: SqlReview<'a>) -> Self {
        self.approval = Approval::Sql(review);
        self
    }
}

fn action(spec: &Spec) -> Result<&'static str> {
    spec.key
        .strip_prefix("serverless_sqldb/v1alpha1/Api/")
        .ok_or(ContractError::Route)
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn major(v: &str) -> Result<()> {
    if v.is_empty() || v.len() > 5 || v.starts_with('0') || !v.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn bounds(minimum: u64, maximum: u64) -> Result<()> {
    if maximum > 15 {
        return Err(ContractError::Limit);
    }
    if maximum == 0 || minimum > maximum {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn scale(s: Subject<'_>, minimum: u32, maximum: u32) -> Result<()> {
    if s.get("cpu_min").is_none() && s.get("cpu_max").is_none() {
        return Err(ContractError::Missing);
    }
    bounds(minimum.into(), maximum.into())?;
    for (field, allowed) in [("cpu_min", minimum), ("cpu_max", maximum)] {
        if let Some(part) = s.get(field)
            && part.integer()? != i128::from(allowed)
        {
            return Err(ContractError::Intent);
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    if op != "ListVersions" {
        s.account().project().ok_or(ContractError::Scope)?;
    }
    for field in s.fields {
        let key = field.field.name;
        if matches!(field.part, Part::Null) {
            return Err(ContractError::Value);
        }
        match key {
            "database_id" | "backup_id" | "from_backup_id" => id(field.part.text()?)?,
            "name" => {
                let name = field.part.text()?;
                if name.len() > 255 || name.trim().is_empty() || name.contains(char::is_control) {
                    return Err(ContractError::Value);
                }
            }
            "version" => major(field.part.text()?)?,
            _ => {}
        }
    }
    if matches!(
        op,
        "ListVersions"
            | "ListDatabases"
            | "GetDatabase"
            | "GetDatabaseBackup"
            | "ListDatabaseBackups"
    ) {
        return Ok(());
    }
    let text = |field: &str| s.get(field).ok_or(ContractError::Missing)?.text();
    let Approval::Sql(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    match (op, review) {
        (
            "CreateDatabase",
            SqlReview::Create {
                account,
                region,
                version,
                name,
                minimum,
                maximum,
                source,
            },
        ) if name == text("name")?
            && version == s.get("version").map(Part::text).transpose()?
            && source == s.get("from_backup_id").map(Part::text).transpose()? =>
        {
            if account != s.account() || Locality::Regional(region) != s.destination.locality() {
                return Err(ContractError::Scope);
            }
            scale(s, minimum, maximum)
        }
        (
            "UpdateDatabase",
            SqlReview::Scale {
                database,
                minimum,
                maximum,
            },
        ) if database == text("database_id")? => scale(s, minimum, maximum),
        ("RestoreDatabaseFromBackup", SqlReview::Restore { database, backup })
            if database == text("database_id")? && backup == text("backup_id")? =>
        {
            Ok(())
        }
        ("ExportDatabaseBackup", SqlReview::Export { database, backup })
            if backup == text("backup_id")? =>
        {
            id(database)
        }
        ("DeleteDatabase", SqlReview::Delete(db)) if db == text("database_id")? => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    match action(spec)? {
        "ListVersions" => result::list(s, data, "versions", result::version),
        "ListDatabases" => result::list(s, data, "databases", result::database),
        "ListDatabaseBackups" => result::list(s, data, "backups", result::backup),
        "GetDatabase"
        | "CreateDatabase"
        | "UpdateDatabase"
        | "DeleteDatabase"
        | "RestoreDatabaseFromBackup" => result::database(s, data),
        "GetDatabaseBackup" => result::backup(s, data),
        "ExportDatabaseBackup" => {
            result::backup(s, data)?;
            let Approval::Sql(SqlReview::Export { database, .. }) = s.intent.approval else {
                return Err(ContractError::Intent);
            };
            equal(data.required("database_id")?, database)
        }
        _ => Err(ContractError::Route),
    }
}
