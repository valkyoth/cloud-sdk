//! C47 is closed over the reviewed source rows, including body and reply mode.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Fields<'a>(pub &'a [Assigned<'a>]);

impl<'a> Fields<'a> {
    pub fn get(self, name: &str) -> Option<&'a Part<'a>> {
        input::find(self.0, Location::Body, name)
    }

    pub fn need(self, name: &str) -> Result<&'a Part<'a>> {
        self.get(name).ok_or(ContractError::Missing)
    }

    pub fn text(self, name: &str) -> Result<&'a str> {
        self.need(name)?.text()
    }

    pub fn optional(self, name: &str) -> Result<Option<&'a str>> {
        self.get(name).map(Part::text).transpose()
    }

    pub fn boolean(self, name: &str) -> Result<Option<bool>> {
        match self.get(name) {
            Some(Part::Bool(value)) => Ok(Some(*value)),
            None => Ok(None),
            _ => Err(ContractError::Value),
        }
    }

    pub fn object(part: &'a Part<'a>) -> Result<Self> {
        match part {
            Part::Object(values) => Ok(Self(values)),
            _ => Err(ContractError::Value),
        }
    }

    pub fn child(self, name: &str) -> Result<Self> {
        Self::object(self.need(name)?)
    }

    pub fn list(self, name: &str) -> Result<&'a [Part<'a>]> {
        let Part::Array(items) = self.need(name)? else {
            return Err(ContractError::Value);
        };
        limit(items.len(), 256)?;
        Ok(items)
    }

    pub fn count(self) -> usize {
        self.0
            .iter()
            .filter(|x| x.field.location == Location::Body)
            .count()
    }
}

pub(super) fn consent(approved: bool) -> Result<()> {
    if !approved {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn bind_path(s: Subject<'_>, name: &str, expected: &str) -> Result<()> {
    if s.path(name).ok_or(ContractError::Missing)?.text()? != expected {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn retention(review: &RdbReview<'_>, expiry: Option<Timestamp>) -> Result<()> {
    let (now, hold) = review.retention.ok_or(ContractError::Intent)?;
    if expiry.is_some_and(|date| date <= now) {
        return Err(ContractError::Value);
    }
    consent(hold.is_none_or(|deadline| deadline <= expiry.unwrap_or(now)))
}

pub(super) fn route(spec: &Spec, name: &str) -> Result<()> {
    let (method, risk, sensitive) = match name {
        "AddInstanceACLRules" | "AddInstanceSettings" | "CreateUser" => {
            (Method::Post, Risk::Mutation, true)
        }
        "CreateDatabase" => (Method::Post, Risk::Mutation, false),
        "CreateInstance"
        | "CreateDatabaseBackup"
        | "ExportDatabaseBackup"
        | "PrepareInstanceLogs" => (Method::Post, Risk::BillableMutation, true),
        "CloneInstance"
        | "CreateEndpoint"
        | "CreateInstanceFromSnapshot"
        | "CreateReadReplica"
        | "CreateReadReplicaEndpoint"
        | "CreateSnapshot" => (Method::Post, Risk::BillableMutation, false),
        "ApplyInstanceMaintenance" | "RestartInstance" | "PurgeInstanceLogs" => {
            (Method::Post, Risk::Destructive, false)
        }
        "RenewInstanceCertificate" => (Method::Post, Risk::Destructive, true),
        "MigrateEndpoint" | "PromoteReadReplica" | "ResetReadReplica" | "UpgradeInstance" => {
            (Method::Post, Risk::BillableDestructive, false)
        }
        "RestoreDatabaseBackup" => (Method::Post, Risk::BillableDestructive, true),
        "DeleteDatabase"
        | "DeleteEndpoint"
        | "DeleteInstance"
        | "DeleteInstanceACLRules"
        | "DeleteInstanceSettings"
        | "DeleteReadReplica"
        | "DeleteSnapshot"
        | "DeleteUser" => (Method::Delete, Risk::Destructive, false),
        "DeleteDatabaseBackup" => (Method::Delete, Risk::Destructive, true),
        "SetInstanceACLRules" | "SetInstanceSettings" | "SetPrivilege" => {
            (Method::Put, Risk::Destructive, true)
        }
        "UpdateUser" => (Method::Patch, Risk::Destructive, true),
        "UpdateDatabaseBackup" => (Method::Patch, Risk::BillableDestructive, true),
        "UpdateInstance" | "UpdateSnapshot" => (Method::Patch, Risk::BillableDestructive, false),
        _ => return Err(ContractError::Route),
    };
    let json = method != Method::Delete
        || matches!(name, "DeleteInstanceACLRules" | "DeleteInstanceSettings");
    let empty = matches!(
        name,
        "DeleteDatabase"
            | "DeleteEndpoint"
            | "DeleteUser"
            | "PurgeInstanceLogs"
            | "RenewInstanceCertificate"
    );
    if spec.owner != 47
        || spec.method != method
        || spec.risk != risk
        || spec.precondition != (name != "CreateDatabase")
        || spec.sensitive_read != sensitive
        || spec.pages.is_some()
        || spec.body
            != if json {
                schema::Body::Json
            } else {
                schema::Body::None
            }
        || !matches!(
            (empty, spec.reply),
            (true, schema::Reply::Empty204) | (false, schema::Reply::Json200)
        )
    {
        return Err(ContractError::Route);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>, name: &str) -> Result<()> {
    route(spec, name)?;
    let Approval::Rdb(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    let fields = Fields(s.fields);
    if spec.method == Method::Patch && fields.count() == 0 {
        return Err(ContractError::Missing);
    }
    // No documented PATCH meaning for clearing these optional fields. In
    // particular, don't turn a null expiry into an implicit retention change.
    if s.fields.iter().any(|f| matches!(f.part, Part::Null)) {
        return Err(ContractError::Value);
    }
    let change = match name {
        "CreateUser"
        | "UpdateUser"
        | "DeleteUser"
        | "SetPrivilege"
        | "CreateDatabase"
        | "DeleteDatabase"
        | "AddInstanceSettings"
        | "SetInstanceSettings"
        | "DeleteInstanceSettings"
        | "AddInstanceACLRules"
        | "SetInstanceACLRules"
        | "DeleteInstanceACLRules" => access::check(s, fields, name, review)?,
        "CreateDatabaseBackup"
        | "DeleteDatabaseBackup"
        | "ExportDatabaseBackup"
        | "RestoreDatabaseBackup"
        | "UpdateDatabaseBackup"
        | "CreateSnapshot"
        | "DeleteSnapshot"
        | "UpdateSnapshot"
        | "CreateInstanceFromSnapshot"
        | "PrepareInstanceLogs"
        | "PurgeInstanceLogs" => recovery::check(s, fields, name, review)?,
        "CreateEndpoint"
        | "DeleteEndpoint"
        | "MigrateEndpoint"
        | "CreateReadReplica"
        | "CreateReadReplicaEndpoint"
        | "DeleteReadReplica"
        | "PromoteReadReplica"
        | "ResetReadReplica" => network::check(s, fields, name, review)?,
        "ApplyInstanceMaintenance"
        | "CloneInstance"
        | "CreateInstance"
        | "DeleteInstance"
        | "RenewInstanceCertificate"
        | "RestartInstance"
        | "UpdateInstance"
        | "UpgradeInstance" => lifecycle::check(s, fields, name, review)?,
        _ => return Err(ContractError::Route),
    };
    review.verify(s, spec, change)
}
