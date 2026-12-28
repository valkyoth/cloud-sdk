//! Regional key lifecycle. No local cryptographic operations.
use super::*;

mod algorithm;
mod import;
mod observe;
pub use algorithm::Algorithm;
pub use import::{Import, ImportPlan, ImportToken, Wrapping};

/// Origin of the key material.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Provider generated.
    Managed,
    /// Imported.
    External,
}
impl Origin {
    fn name(self) -> &'static str {
        match self {
            Self::Managed => "scaleway_kms",
            Self::External => "external",
        }
    }
}

/// Reviewed protection level, independent of the delete protection flag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Software.
    Software,
    /// Hardware security module.
    Hsm,
}
impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Software => "software",
            Self::Hsm => "hsm",
        }
    }
}

/// One observed key lifecycle state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Available for authorized use.
    Enabled,
    /// Disabled.
    Disabled,
    /// Waiting for an external import.
    Pending,
    /// Deletion was requested at this time.
    Scheduled(Timestamp),
}

/// A reviewed automatic rotation schedule.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rotation {
    /// One day through 365 days.
    pub period: Duration,
    /// If supplied, must be in the future at review.
    pub next: Option<Timestamp>,
}

/// Exact properties of a new key.
#[derive(Clone, Copy)]
pub struct Creation {
    /// Approved purpose and algorithm.
    pub algorithm: Algorithm,
    /// Key origin.
    pub origin: Origin,
    /// Protection level.
    pub level: Level,
    /// Deletion protection, inverse of `unprotected`.
    pub protected: bool,
    /// Explicit rotation policy or no policy.
    pub rotation: Option<Rotation>,
}

/// Fresh, independently project-verified metadata. Not a provider-side CAS.
#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    /// Exact key UUID.
    pub id: ResourceId<'a>,
    /// Immutable key usage.
    pub algorithm: Algorithm,
    /// Key material source.
    pub origin: Origin,
    /// Protection level.
    pub level: Level,
    /// Current rotation count.
    pub rotations: u32,
    /// Observed availability or deletion time.
    pub state: State,
    /// Deletion protection.
    pub protected: bool,
    /// Provider lock.
    pub locked: bool,
    /// Existing automatic schedule, if any.
    pub rotation: Option<Rotation>,
}

/// Effects requiring separate review in addition to the generic permit.
#[derive(Clone, Copy)]
pub enum Change<'a> {
    /// Edit metadata; `Some` replaces the automatic schedule, `None` retains it.
    Update(Option<Rotation>),
    /// Disable subsequent use.
    Disable,
    /// Allow subsequent use.
    Enable,
    /// Prevent deletion.
    Protect,
    /// Allow a separate deletion request.
    Unprotect,
    /// Generate new material. Old rotations remain available for decryption.
    Rotate,
    /// Assume irreversible loss, including dependent ciphertext and data keys.
    DeletePermanently,
    /// Restore the key and its rotations before the supplied exclusive deadline.
    RestoreBefore(Timestamp),
    /// Delete one reviewed, live external material index, never an omitted default.
    DeleteMaterial(u32),
    /// Request a wrapping public key and import token.
    Parameters(ImportPlan<'a>),
    /// Import already wrapped external material, not the deprecated cleartext form.
    Import(Import<'a>),
    /// Retrieve a public key; the caller must independently verify its identity.
    PublicKey,
}

fn policy(s: Subject<'_>, now: Timestamp, expected: Option<Rotation>) -> Result<()> {
    let actual = nested(s, "rotation_policy")?
        .map(|p| -> Result<_> {
            let period = Duration::parse(required(p, "rotation_period")?)?;
            interval(period, 86_400)?;
            let next = optional(p, "next_rotation_at")?
                .map(Timestamp::parse)
                .transpose()?;
            valid(next.is_none_or(|t| t > now))?;
            Ok(Rotation { period, next })
        })
        .transpose()?;
    confirm(actual == expected)
}

fn create(s: Subject<'_>) -> Result<()> {
    let (now, Action::CreateKey(c)) = reviewed(s)? else {
        return Err(ContractError::Intent);
    };
    confirm(
        required(s, "origin")? == c.origin.name()
            && required(s, "protection_level")? == c.level.name()
            && flag(s, "unprotected")? != c.protected
            && (c.origin == Origin::Managed || c.rotation.is_none()),
    )?;
    let usage = nested(s, "usage")?.ok_or(ContractError::Missing)?;
    confirm(
        usage.fields.len() == 1
            && optional(usage, c.algorithm.usage())? == Some(c.algorithm.name()),
    )?;
    policy(s, now, c.rotation)
}

impl Snapshot<'_> {
    pub(super) fn available(self, now: Timestamp) -> Result<()> {
        confirm(!self.locked && !matches!(self.state, State::Scheduled(_)))?;
        if let Some(policy) = self.rotation {
            interval(policy.period, 86_400)?;
            confirm(self.origin == Origin::Managed && policy.next.is_some_and(|t| t > now))?;
        }
        confirm(self.state != State::Pending || self.origin == Origin::External)
    }
}

fn change(s: Subject<'_>, op: &str) -> Result<()> {
    let (now, Action::Key(key, action)) = reviewed(s)? else {
        return Err(ContractError::Intent);
    };
    confirm(required(s, "key_id")? == key.id.as_str() && !key.locked)?;
    if let ("RestoreKey", Change::RestoreBefore(before), State::Scheduled(requested)) =
        (op, action, key.state)
    {
        return Recovery { requested, before }.check(now);
    }
    key.available(now)?;
    let managed = key.origin == Origin::Managed;
    let enabled = key.state == State::Enabled;
    match (op, action) {
        ("UpdateKey", Change::Update(rotation)) => {
            patch(s)?;
            confirm(managed || rotation.is_none())?;
            policy(s, now, rotation)
        }
        ("DeleteKey", Change::DeletePermanently) => confirm(!key.protected),
        ("EnableKey", Change::Enable) => confirm(key.state == State::Disabled),
        ("DisableKey", Change::Disable) => confirm(enabled),
        ("ProtectKey", Change::Protect) => confirm(!key.protected),
        ("UnprotectKey", Change::Unprotect) => confirm(key.protected),
        ("RotateKey", Change::Rotate) => confirm(enabled && managed && key.rotations < u32::MAX),
        ("GetPublicKey", Change::PublicKey) => {
            confirm(enabled && key.algorithm != Algorithm::Aes256Gcm)
        }
        ("DeleteKeyMaterial", Change::DeleteMaterial(index)) => {
            let value = s.get("key_rotation_index").ok_or(ContractError::Missing)?;
            confirm(
                !managed
                    && !key.protected
                    && key.state != State::Pending
                    && index <= key.rotations
                    && value.integer()? == i128::from(index),
            )
        }
        ("GenerateKeyMaterialImportParameters", Change::Parameters(plan)) => {
            plan.check(s, key)?;
            confirm(
                !managed
                    && key.state == State::Pending
                    && required(s, "wrapping_algorithm")? == plan.wrapping.name(),
            )
        }
        ("ImportKeyMaterial", Change::Import(input)) => {
            confirm(!managed && key.state == State::Pending)?;
            input.check(s, key)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        "ListAlgorithms" => filter(s, "usages", algorithm::usage),
        "ListKeys" => {
            if let Some(usage) = optional(s, "usage")? {
                algorithm::usage(usage)?;
            }
            valid(optional(s, "protection_level")?.is_none_or(|v| matches!(v, "software" | "hsm")))
        }
        "ListKeyRotations" => filter(s, "status", |v| valid(matches!(v, "enabled" | "deleted"))),
        "GetKey" => id(required(s, "key_id")?),
        "CreateKey" => create(s),
        "UpdateKey"
        | "DeleteKey"
        | "EnableKey"
        | "DisableKey"
        | "ProtectKey"
        | "UnprotectKey"
        | "RotateKey"
        | "GetPublicKey"
        | "RestoreKey"
        | "DeleteKeyMaterial"
        | "GenerateKeyMaterialImportParameters"
        | "ImportKeyMaterial" => change(s, op),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListAlgorithms" => algorithm::catalog(s, data),
        "ListKeys" => observe::list(s, data),
        "ListKeyRotations" => observe::rotations(s, data),
        "GenerateKeyMaterialImportParameters" => import::parameters(s, data),
        "GetPublicKey" => observe::public(data),
        "GetKey" | "CreateKey" | "UpdateKey" | "EnableKey" | "DisableKey" | "ProtectKey"
        | "UnprotectKey" | "RotateKey" | "RestoreKey" | "ImportKeyMaterial" => {
            observe::key(s, op, data)
        }
        // The two empty results must never reach the JSON path.
        _ => Err(ContractError::Route),
    }
}
