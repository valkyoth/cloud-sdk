use super::*;
use crate::wire::scalar::parse_u32;

fn revision(text: &str) -> Result<u32> {
    valid(!text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit()))?;
    Ok(parse_u32(text)?)
}

/// Numeric selectors, or metadata aliases pinned to an independent resolution.
/// Neither alias is accepted for a mutation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selector {
    /// Canonical positive decimal.
    Exact(u32),
    /// Latest, expected to resolve to this revision.
    Latest(u32),
    /// Latest enabled, expected to resolve to this revision.
    LatestEnabled(u32),
}
impl Selector {
    pub(in super::super) fn check(self, text: &str) -> Result<()> {
        valid(self.number() != 0)?;
        confirm(match self {
            Self::Exact(n) => revision(text)? == n,
            Self::Latest(_) => text == "latest",
            Self::LatestEnabled(_) => text == "latest_enabled",
        })
    }

    /// The one reviewed numeric resolution.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::Exact(n) | Self::Latest(n) | Self::LatestEnabled(n) => n,
        }
    }

    pub(in super::super) fn matches(self, version: Version) -> bool {
        self.number() == version.revision
            && match self {
                Self::Exact(_) => true,
                Self::Latest(_) => version.latest,
                Self::LatestEnabled(_) => version.status == Status::Enabled,
            }
    }
}

/// Reviewed status of a specific secret version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Available for authorized access.
    Enabled,
    /// Not accessible.
    Disabled,
    /// Deletion was requested at this time.
    Scheduled(Timestamp),
    /// Irreversible.
    Deleted,
}

/// Exact revision and its expiration rules.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Version {
    /// Positive, starting at one.
    pub revision: u32,
    /// Latest at observation time.
    pub latest: bool,
    /// Availability and recovery status.
    pub status: Status,
    /// Observed absolute expiration or access-triggered behavior.
    pub properties: Option<Properties>,
}

/// A separate, numeric-only version action.
#[derive(Clone, Copy)]
pub enum VersionChange {
    /// Update description or replace the expiry rules.
    Update(Option<Properties>),
    /// Allow subsequent access.
    Enable,
    /// Block subsequent access.
    Disable,
    /// Assume irreversible loss, even if a recovery period might apply.
    DeletePermanently,
    /// Independently checked restoration with expected access after recovery.
    Restore {
        /// Exclusive deadline, no later than seven days after scheduling.
        before: Timestamp,
        /// Expect the restored revision to be accessible.
        enabled: bool,
    },
}

fn restore(requested: Timestamp, before: Timestamp, now: Timestamp) -> Result<()> {
    Recovery { requested, before }.check(now)?;
    let end = requested
        .seconds()
        .checked_add(604_800)
        .ok_or(ContractError::Value)?;
    confirm(before <= Timestamp::new(end, requested.nanos())?)
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    let parent = required(s, "secret_id")?;
    if op == "ListSecretVersions" {
        return filter(s, "status", |v| {
            valid(matches!(
                v,
                "enabled" | "disabled" | "scheduled_for_deletion" | "deleted"
            ))
        });
    }
    let text = required(s, "revision")?;
    let (now, action) = reviewed(s)?;
    if op == "GetSecretVersion" {
        let Action::InspectVersion(id, selector) = action else {
            return Err(ContractError::Intent);
        };
        confirm(id.as_str() == parent)?;
        return selector.check(text);
    }
    let Action::Version(secret, version, change) = action else {
        return Err(ContractError::Intent);
    };
    confirm(secret.id.as_str() == parent && secret.versions != 0)?;
    secret.active()?;
    Selector::Exact(version.revision).check(text)?;
    if let Some(expiry) = version.properties
        && !matches!(change, VersionChange::DeletePermanently)
    {
        expiry.live(now)?;
    }
    let status = version.status;
    match (op, change, status) {
        ("EnableSecretVersion", VersionChange::Enable, Status::Disabled)
        | ("DisableSecretVersion", VersionChange::Disable, Status::Enabled) => Ok(()),
        (
            "UpdateSecretVersion",
            VersionChange::Update(replacement),
            Status::Enabled | Status::Disabled,
        ) => {
            patch(s)?;
            confirm(expiry::properties(s, now)? == replacement)
        }
        (
            "DeleteSecretVersion",
            VersionChange::DeletePermanently,
            Status::Enabled | Status::Disabled,
        ) => {
            secret.unshared()?;
            confirm(!secret.settings.protected)
        }
        ("RestoreSecretVersion", VersionChange::Restore { before, .. }, Status::Scheduled(t)) => {
            restore(t, before, now)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(in super::super) fn read(s: Subject<'_>, v: &Value) -> Result<Version> {
    let parent = required(s, "secret_id")?;
    equal(v.required("secret_id")?, parent)?;
    equal(v.required("region")?, locality(s)?.as_str())?;
    let n = number(v, "revision")?;
    valid(n > 0)?;
    if let Some(srn) = present(v, "srn")? {
        srn.with_text(|value| {
            let srn = Srn::parse(value).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                Some(("secrets", parent)),
                "versions",
            )
            .map_err(|_| ContractError::Scope)?;
            scope(revision(srn.resource_id())? == n)
        })??;
    }
    details(s, v)?;
    dates(v)?;
    let schedule = time(v, "deletion_requested_at")?;
    let deleted = time(v, "deleted_at")?;
    let status = v
        .required("status")?
        .with_text(|x| match (x, schedule, deleted) {
            ("enabled", None, None) => Ok(Status::Enabled),
            ("disabled", None, None) => Ok(Status::Disabled),
            ("scheduled_for_deletion", Some(t), None) => Ok(Status::Scheduled(t)),
            ("deleted", _, Some(_)) => Ok(Status::Deleted),
            _ => Err(ContractError::Value),
        })??;
    Ok(Version {
        revision: n,
        status,
        latest: v.required("latest")?.boolean()?,
        properties: expiry::returned_properties(v)?,
    })
}

pub(super) fn list(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<m::ListSecretVersionsResponse>(data)?;
    let items = data.required("versions")?.array()?;
    unique(items, Some("revision"), 100)?;
    let mut latest = None;
    let mut highest = 0;
    for item in items {
        let version = read(s, item)?;
        selected(s, "status", item.required("status")?)?;
        highest = highest.max(version.revision);
        if version.latest {
            valid(latest.replace(version.revision).is_none())?;
        }
    }
    valid(latest.is_none_or(|n| n == highest))
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<m::SecretVersion>(data)?;
    let actual = read(s, data)?;
    match reviewed(s)?.1 {
        Action::InspectVersion(_, selector) => scope(selector.matches(actual)),
        Action::Version(_, mut expected, change) => {
            match change {
                VersionChange::Enable | VersionChange::Restore { enabled: true, .. } => {
                    expected.status = Status::Enabled
                }
                VersionChange::Disable | VersionChange::Restore { enabled: false, .. } => {
                    expected.status = Status::Disabled
                }
                VersionChange::Update(Some(p)) => expected.properties = Some(p),
                VersionChange::Update(None) => (),
                VersionChange::DeletePermanently => return Err(ContractError::Route),
            }
            scope(actual == expected)
        }
        _ => Err(ContractError::Intent),
    }
}
