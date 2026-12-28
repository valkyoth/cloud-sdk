use super::*;
use crate::credentials::{MAX_ONE_TIME_SECRET_BYTES, OneTimeSecret};

/// Explicit decision to create a new immutable version.
#[derive(Clone, Copy)]
pub struct Publish<'a> {
    /// The exact caller-owned protected payload.
    pub data: &'a SecretBuffer<'a>,
    /// Independently observed latest revision. None only for a new container.
    pub previous: Option<Version>,
    /// Authorize disabling the previously enabled revision.
    pub disable_previous: bool,
    /// Optional caller-supplied checksum. Verification is provider-side.
    pub crc32: Option<u32>,
}

/// Route to the reviewed secret. The path request still requires a pinned
/// secret ID on the response and a project in the request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Address {
    /// Exact UUID.
    Id,
    /// Exact path and name. The caller must independently verify the binding.
    Path,
}

/// Independently confirmed consequence of an access, including an uncertain
/// outcome such as cancellation after sending the request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OnAccess {
    /// No access-triggered expiration.
    Retain,
    /// Reading may disable this version.
    Disable,
    /// Reading may permanently delete this version.
    Delete,
}

/// A reviewed disclosure. Both GET routes require a billable destructive permit.
#[derive(Clone, Copy)]
pub struct Access {
    /// ID or the exact project, name and path in the snapshot.
    pub address: Address,
    /// Expected spelling and resolved revision.
    pub selector: Selector,
    /// Current properties of that revision, checked independently.
    pub version: Version,
    /// Confirmed single-use effect or its absence.
    pub effect: OnAccess,
    /// Expected provider checksum. None requires no stored checksum.
    pub crc32: Option<u32>,
}

fn crc(value: Option<&Part<'_>>) -> Result<Option<u32>> {
    value
        .map(|item| u32::try_from(item.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

fn next(secret: Snapshot<'_>, publish: Publish<'_>) -> Result<u32> {
    match publish.previous {
        None => {
            confirm(secret.versions == 0 && !publish.disable_previous)?;
            Ok(1)
        }
        Some(v) => {
            confirm(
                secret.versions != 0
                    && v.latest
                    && v.revision > 0
                    && (!publish.disable_previous || v.status == Status::Enabled),
            )?;
            v.revision.checked_add(1).ok_or(ContractError::Limit)
        }
    }
}

fn access(s: Subject<'_>, op: &str, secret: Snapshot<'_>, a: Access, now: Timestamp) -> Result<()> {
    secret.active()?;
    confirm(secret.versions > 0 && a.version.status == Status::Enabled)?;
    match (op, a.address) {
        ("AccessSecretVersion", Address::Id) => {
            confirm(required(s, "secret_id")? == secret.id.as_str())?
        }
        ("AccessSecretVersionByPath", Address::Path) => {
            required(s, "project_id")?;
            confirm(
                required(s, "secret_path")? == secret.settings.path
                    && required(s, "secret_name")? == secret.settings.name,
            )?;
        }
        _ => return Err(ContractError::Intent),
    }
    a.selector.check(required(s, "revision")?)?;
    confirm(a.selector.matches(a.version))?;
    let effect = if let Some(props) = a.version.properties {
        props.live(now)?;
        match (props.once, props.action) {
            (false, _) => OnAccess::Retain,
            (true, Expiration::Delete) => OnAccess::Delete,
            (true, Expiration::Disable) => OnAccess::Disable,
        }
    } else {
        confirm(secret.settings.policy.is_none())?;
        OnAccess::Retain
    };
    // Neither a mutable name nor a moving alias is safe for consuming access:
    // checking the echoed ID or revision after the fact would be too late.
    confirm(
        effect == a.effect
            && (effect == OnAccess::Retain
                || (a.address == Address::Id && matches!(a.selector, Selector::Exact(_)))),
    )
}

pub(in super::super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    let (now, action) = reviewed(s)?;
    match (op, action) {
        ("CreateSecretVersion", Action::Publish(secret, publish)) => {
            secret.active()?;
            confirm(
                required(s, "secret_id")? == secret.id.as_str()
                    && flag(s, "disable_previous")? == publish.disable_previous
                    && crc(s.get("data_crc32"))? == publish.crc32,
            )?;
            next(secret, publish)?;
            protected::input(s, "data", Some(publish.data), MAX_ONE_TIME_SECRET_BYTES)
        }
        ("AccessSecretVersion" | "AccessSecretVersionByPath", Action::Access(secret, review)) => {
            access(s, op, secret, review, now)
        }
        _ => Err(ContractError::Intent),
    }
}

fn expires(created: Timestamp, ttl: Duration) -> Result<Timestamp> {
    let extra = u32::try_from(ttl.nanos()).map_err(|_| ContractError::Value)?;
    let nanos = created
        .nanos()
        .checked_add(extra)
        .ok_or(ContractError::Limit)?;
    let seconds = created
        .seconds()
        .checked_add(ttl.seconds())
        .and_then(|t| t.checked_add(i64::from(nanos / 1_000_000_000)))
        .ok_or(ContractError::Limit)?;
    Ok(Timestamp::new(seconds, nanos % 1_000_000_000)?)
}

fn inheritance(v: &Value, policy: Option<Policy>, observed: Option<Properties>) -> Result<()> {
    match (policy, observed) {
        (None, None) => Ok(()),
        (Some(p), Some(actual)) => {
            let time = match p.time {
                Some(ttl) => Some(expires(
                    time(v, "created_at")?.ok_or(ContractError::Missing)?,
                    ttl,
                )?),
                None => None,
            };
            scope(
                actual
                    == Properties {
                        time,
                        once: p.once,
                        action: p.action,
                    },
            )
        }
        _ => Err(ContractError::Scope),
    }
}

pub(in super::super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let (_, action) = reviewed(s)?;
    match (op, action) {
        ("CreateSecretVersion", Action::Publish(secret, publish)) => {
            strict::<m::SecretVersion>(data)?;
            let v = version::read(s, data)?;
            scope(v.revision == next(secret, publish)? && v.latest && v.status == Status::Enabled)?;
            inheritance(data, secret.settings.policy, v.properties)
        }
        ("AccessSecretVersion" | "AccessSecretVersionByPath", Action::Access(secret, review)) => {
            strict::<m::AccessSecretVersionResponse>(data)?;
            equal(data.required("secret_id")?, secret.id.as_str())?;
            equal(data.required("type")?, secret.settings.kind.name())?;
            let crc = present(data, "data_crc32")?
                .map(|_| number(data, "data_crc32"))
                .transpose()?;
            scope(number(data, "revision")? == review.selector.number() && crc == review.crc32)?;
            protected::encoded(data, "data", MAX_ONE_TIME_SECRET_BYTES)?;
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

macro_rules! disclosure {
    ($operation:ty) => {
        impl ControlResponse<$operation> {
            /// Consume this response and decode the untyped secret payload
            /// into protected single-delivery storage. Recheck the intended
            /// identity and resolved revision before releasing any bytes.
            /// Never log the payload or persist the original encoded view.
            pub fn into_secret(
                self,
                expected: ResourceId<'_>,
                revision: u32,
            ) -> Result<OneTimeSecret> {
                use m::AccessSecretVersionResponse as Reply;
                let view = self.data()?;
                scope(
                    view.get(Reply::SECRET_ID)?
                        .required()?
                        .inspect(|id| id == expected.as_str())?
                        && view.get(Reply::REVISION)?.required()? == revision,
                )?;
                protected::once(
                    view.get(Reply::DATA)?.required()?,
                    MAX_ONE_TIME_SECRET_BYTES,
                )
            }
        }
    };
}

disclosure!(m::AccessSecretVersion);
disclosure!(m::AccessSecretVersionByPath);
