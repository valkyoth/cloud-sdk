//! Secret containers, sharing, expiration and version lifecycle.
use super::*;

mod expiry;
mod observe;
pub(super) mod value;
mod version;
pub use expiry::{Expiration, Expiry, Policy, Properties};
pub use value::{Access, Address, OnAccess, Publish};
pub use version::{Selector, Status, Version, VersionChange};

/// Provider type, not a local payload interpreter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Opaque bytes.
    Opaque,
    /// Certificate material.
    Certificate,
    /// Key/value object.
    KeyValue,
    /// Basic credentials.
    Basic,
    /// Database credentials.
    Database,
    /// SSH key material.
    Ssh,
}
impl Kind {
    /// Provider spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Certificate => "certificate",
            Self::KeyValue => "key_value",
            Self::Basic => "basic_credentials",
            Self::Database => "database_credentials",
            Self::Ssh => "ssh_key",
        }
    }
}

fn kind(name: &str) -> Result<()> {
    valid(
        [
            Kind::Opaque,
            Kind::Certificate,
            Kind::KeyValue,
            Kind::Basic,
            Kind::Database,
            Kind::Ssh,
        ]
        .iter()
        .any(|k| k.name() == name),
    )
}

fn path(value: &str) -> Result<()> {
    limit(value.len(), 1024)?;
    if value == "/" {
        return Ok(());
    }
    let segments = value.strip_prefix('/').ok_or(ContractError::Value)?;
    let segments = segments.strip_suffix('/').unwrap_or(segments);
    for component in segments.split('/') {
        label(component)?;
        valid(!component.contains(['%', '?', '#']))?;
    }
    Ok(())
}

/// Exact creation policy. Independently validate the selected key's project,
/// region, purpose, lifecycle and permissions before submitting.
#[derive(Clone, Copy)]
pub struct Creation<'a> {
    /// Secret name, never a path or a value.
    pub name: &'a str,
    /// Exact absolute folder path.
    pub path: &'a str,
    /// Payload type.
    pub kind: Kind,
    /// Deletion protection.
    pub protected: bool,
    /// Customer key UUID, or explicit use of provider-managed internal encryption.
    pub key: Option<ResourceId<'a>>,
    /// Default expiration of new versions, or no expiration.
    pub policy: Option<Policy>,
}

impl Creation<'_> {
    fn check(self) -> Result<()> {
        label(self.name)?;
        path(self.path)?;
        if let Some(policy) = self.policy {
            policy.check()?;
        }
        Ok(())
    }
}

/// A product that may access and manage the secret after the change.
#[derive(Clone, Copy)]
pub enum Owner {
    /// Edge Services.
    Edge,
    /// Site-to-site VPN.
    Vpn,
}

/// Fresh observation. A product-managed secret cannot be changed here.
#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    /// Parent secret UUID.
    pub id: ResourceId<'a>,
    /// Current metadata and protection policy.
    pub settings: Creation<'a>,
    /// Version count, not a substitute for an observed revision.
    pub versions: u32,
    /// The provider has not locked this secret.
    pub ready: bool,
    /// Managed by another product.
    pub managed: bool,
    /// Edge Services already has access.
    pub edge: bool,
    /// Site-to-site VPN already has access.
    pub vpn: bool,
    /// Present only when scheduled for deletion.
    pub deletion: Option<Timestamp>,
}

impl Snapshot<'_> {
    fn active(self) -> Result<()> {
        self.settings.check()?;
        confirm(self.ready && !self.managed && self.deletion.is_none())
    }
    fn unshared(self) -> Result<()> {
        confirm(!self.edge && !self.vpn)
    }
}

/// A single container action.
#[derive(Clone, Copy)]
pub enum Change {
    /// Edit metadata, optionally replacing the expiration policy.
    Update(Option<Policy>),
    /// Grant product access and management.
    AddOwner(Owner),
    /// Prevent deletion.
    Protect,
    /// Allow a separate deletion.
    Unprotect,
    /// Assume irreversible loss of every version.
    DeletePermanently,
    /// Restore the secret before this exclusive, verified deadline.
    RestoreBefore(Timestamp),
}

fn create(s: Subject<'_>) -> Result<()> {
    let (_, Action::CreateSecret(c)) = reviewed(s)? else {
        return Err(ContractError::Intent);
    };
    c.check()?;
    confirm(
        required(s, "type")? == c.kind.name()
            && required(s, "name")? == c.name
            && required(s, "path")? == c.path
            && flag(s, "protected")? == c.protected
            && optional(s, "key_id")? == c.key.map(ResourceId::as_str)
            && expiry::policy(s)? == c.policy,
    )
}

fn change(s: Subject<'_>, op: &str) -> Result<()> {
    let (now, Action::Secret(secret, action)) = reviewed(s)? else {
        return Err(ContractError::Intent);
    };
    confirm(required(s, "secret_id")? == secret.id.as_str())?;
    if let ("RestoreSecret", Change::RestoreBefore(before), Some(requested)) =
        (op, action, secret.deletion)
    {
        confirm(secret.ready && !secret.managed)?;
        return Recovery { requested, before }.check(now);
    }
    secret.active()?;
    match (op, action) {
        ("UpdateSecret", Change::Update(replacement)) => {
            patch(s)?;
            confirm(expiry::policy(s)? == replacement)
        }
        ("DeleteSecret", Change::DeletePermanently) => {
            secret.unshared()?;
            confirm(!secret.settings.protected)
        }
        ("AddSecretOwner", Change::AddOwner(owner)) => {
            let product = required(s, "product")?;
            confirm(match owner {
                Owner::Edge => product == "edge_services" && !secret.edge,
                Owner::Vpn => product == "s2s_vpn" && !secret.vpn,
            })
        }
        ("ProtectSecret", Change::Protect) => confirm(!secret.settings.protected),
        ("UnprotectSecret", Change::Unprotect) => confirm(secret.settings.protected),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    if let Some(value) = optional(s, "path")? {
        path(value)?;
    }
    if let Some(value) = optional(s, "type")? {
        kind(value)?;
    }
    match op {
        "ListSecrets" | "ListTags" | "ListSecretTypes" => Ok(()),
        "BrowseSecrets" => {
            required(s, "project_id")?;
            path(required(s, "prefix")?)
        }
        "GetSecret" => id(required(s, "secret_id")?),
        "CreateSecret" => create(s),
        "UpdateSecret" | "AddSecretOwner" | "DeleteSecret" | "ProtectSecret"
        | "UnprotectSecret" | "RestoreSecret" => change(s, op),
        "ListSecretVersions"
        | "GetSecretVersion"
        | "UpdateSecretVersion"
        | "DeleteSecretVersion"
        | "EnableSecretVersion"
        | "DisableSecretVersion"
        | "RestoreSecretVersion" => version::request(s, op),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListSecretTypes" | "ListTags" => observe::catalog(op, data),
        "BrowseSecrets" => observe::browse(s, data),
        "ListSecrets" => observe::list(s, data),
        "GetSecret" | "CreateSecret" | "UpdateSecret" | "ProtectSecret" | "UnprotectSecret"
        | "RestoreSecret" => observe::secret(s, op, data),
        "ListSecretVersions" => version::list(s, data),
        "GetSecretVersion"
        | "UpdateSecretVersion"
        | "EnableSecretVersion"
        | "DisableSecretVersion"
        | "RestoreSecretVersion" => version::response(s, data),
        _ => Err(ContractError::Route),
    }
}
