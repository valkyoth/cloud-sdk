use super::*;

/// Explicit consequence of expiration.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Expiration {
    /// Disable the revision.
    Disable,
    /// Assume irreversible deletion.
    Delete,
}
impl Expiration {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "disable" => Ok(Self::Disable),
            "delete" => Ok(Self::Delete),
            _ => Err(ContractError::Value),
        }
    }
}

/// At least one of the time and single-access triggers must be present.
/// If both exist, either can expire the version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Expiry<T> {
    /// Relative lifetime for a container or absolute expiration for a version.
    pub time: Option<T>,
    /// A single access can cause expiration, even if delivery is uncertain.
    pub once: bool,
    /// Audited effect.
    pub action: Expiration,
}

/// Secret policy inherited by versions.
pub type Policy = Expiry<Duration>;
/// Absolute properties of one revision.
pub type Properties = Expiry<Timestamp>;

impl Policy {
    pub(super) fn check(self) -> Result<()> {
        valid(self.time.is_some() || self.once)?;
        if let Some(ttl) = self.time {
            interval(ttl, 1)?;
        }
        Ok(())
    }
}
impl Properties {
    pub(super) fn live(self, now: Timestamp) -> Result<()> {
        confirm((self.time.is_some() || self.once) && self.time.is_none_or(|t| t > now))
    }
}

fn input<T>(s: Subject<'_>, time: Option<T>) -> Result<Expiry<T>> {
    let once = flag(s, "expires_once_accessed")?;
    valid(time.is_some() || once)?;
    Ok(Expiry {
        time,
        once,
        action: Expiration::parse(required(s, "action")?)?,
    })
}

pub(super) fn policy(s: Subject<'_>) -> Result<Option<Policy>> {
    nested(s, "ephemeral_policy")?
        .map(|p| {
            let ttl = optional(p, "time_to_live")?
                .map(Duration::parse)
                .transpose()?;
            let policy = input(p, ttl)?;
            policy.check()?;
            Ok(policy)
        })
        .transpose()
}

pub(super) fn properties(s: Subject<'_>, now: Timestamp) -> Result<Option<Properties>> {
    nested(s, "ephemeral_properties")?
        .map(|p| {
            let at = optional(p, "expires_at")?
                .map(Timestamp::parse)
                .transpose()?;
            let props = input(p, at)?;
            props.live(now)?;
            Ok(props)
        })
        .transpose()
}

fn observed<T>(v: &Value, time: Option<T>) -> Result<Expiry<T>> {
    let once = v.required("expires_once_accessed")?.boolean()?;
    valid(time.is_some() || once)?;
    Ok(Expiry {
        time,
        once,
        action: v.required("action")?.with_text(Expiration::parse)??,
    })
}

pub(super) fn returned_policy(v: &Value) -> Result<Option<Policy>> {
    present(v, "ephemeral_policy")?
        .map(|p| {
            let ttl = present(p, "time_to_live")?
                .map(|t| t.with_text(Duration::parse))
                .transpose()?
                .transpose()?;
            let policy = observed(p, ttl)?;
            policy.check()?;
            Ok(policy)
        })
        .transpose()
}

pub(super) fn returned_properties(v: &Value) -> Result<Option<Properties>> {
    present(v, "ephemeral_properties")?
        .map(|p| {
            let at = time(p, "expires_at")?;
            if let (Some(a), Some(b)) = (time(v, "created_at")?, at) {
                valid(a < b)?;
            }
            observed(p, at)
        })
        .transpose()
}
