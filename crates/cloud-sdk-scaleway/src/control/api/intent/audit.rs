//! Organization-bound Audit Trail and Environmental Footprint.
use super::*;
use crate::{
    identity::{BucketName, OrganizationId, Region, ResourceId, Srn, Zone},
    wire::{
        json::Kind,
        scalar::{Duration, Timestamp},
    },
};

mod events;
mod footprint;
mod requests;
mod responses;

pub(super) use requests::request;
pub(super) use responses::response;

/// Independent approval. Validate ownership, freshness and the full prepared
/// request separately. No CEL, returned resource link or PDF is ever executed.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum AuditChange<'a> {
    /// One approved custom alert predicate and occurrence threshold.
    Predicate(&'a str, &'a str, u32),
    /// Change metadata or delete the selected rule; never a bulk grant.
    Rule(ResourceId<'a>),
    /// Ordered, distinct selection of existing rules.
    Rules(&'a [ResourceId<'a>]),
    /// Explicit replacement with no enabled rules, not an omitted field.
    DisableAll,
    /// Export to this exact verified bucket, region, project and prefix.
    Export {
        /// Approved bucket.
        bucket: BucketName<'a>,
        /// Approved storage region, independent of the trail.
        region: Region,
        /// Approved project selection; None approves the service default.
        project: Option<ProjectId<'a>>,
        /// Exact prefix; None approves the service default.
        prefix: Option<&'a str>,
    },
    /// Remove one verified export job. This does not erase existing objects.
    RemoveExport(ResourceId<'a>),
    /// Approve sending audit events to exactly this Cockpit project.
    Cockpit(ProjectId<'a>),
    /// Approve an organization-wide PDF for the selected period and report type.
    Report(&'a str, &'a str),
}

/// Evidence for one versioned operation, organization and locality.
#[derive(Clone, Copy)]
pub struct AuditReview<'a> {
    operation: &'static str,
    organization: OrganizationId<'a>,
    locality: Locality,
    change: AuditChange<'a>,
}

impl<'a> AuditReview<'a> {
    /// Pin the exact operation, including enable vs disable vs replace.
    pub fn new<O: Operation>(
        organization: OrganizationId<'a>,
        locality: Locality,
        change: AuditChange<'a>,
    ) -> Result<Self> {
        if O::SPEC.owner != 67 || O::SPEC.method == Method::Get {
            return Err(ContractError::Route);
        }
        O::route(locality)?;
        Ok(Self {
            operation: O::ID,
            organization,
            locality,
            change,
        })
    }
}

impl<'a> Intent<'a> {
    /// Select reviewed Audit Trail or impact report evidence, replacing other approvals.
    pub const fn audit(mut self, review: &'a AuditReview<'a>) -> Self {
        self.approval = Approval::Audit(review);
        self
    }
}

fn action(spec: &Spec) -> Result<&'static str> {
    match spec.service.as_str() {
        "audit-trail" => spec.key.strip_prefix("audit_trail/v1alpha1/Api/"),
        "environmental-footprint" => spec
            .key
            .strip_prefix("environmental_footprint/v1alpha1/UserApi/"),
        _ => None,
    }
    .ok_or(ContractError::Route)
}

fn confirm(value: bool) -> Result<()> {
    if !value {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn valid(value: bool) -> Result<()> {
    if !value {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn in_scope(value: bool) -> Result<()> {
    if !value {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn bounded(text: &str, max: usize) -> Result<()> {
    if text.len() > max {
        return Err(ContractError::Limit);
    }
    valid(!text.trim().is_empty() && !text.contains(char::is_control))
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn field<'a>(s: Subject<'a>, k: &str) -> Result<&'a Part<'a>> {
    s.get(k).ok_or(ContractError::Missing)
}

fn child<'a>(s: Subject<'a>, k: &str) -> Result<Subject<'a>> {
    let Part::Object(fields) = field(s, k)? else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

fn optional<'a>(s: Subject<'a>, k: &str) -> Result<Option<&'a str>> {
    s.get(k).map(Part::text).transpose()
}

fn present<'a>(v: &'a Value, k: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(k)?.filter(|x| x.kind() != Kind::Null))
}

fn stamp(value: &str) -> Result<Timestamp> {
    Timestamp::parse(value).map_err(|_| ContractError::Value)
}

fn range(
    s: Subject<'_>,
    lower: &str,
    upper: &str,
    maximum_seconds: i64,
    inclusive: bool,
) -> Result<()> {
    let after = optional(s, lower)?.map(stamp).transpose()?;
    let before = optional(s, upper)?.map(stamp).transpose()?;
    if let (Some(start), Some(end)) = (after, before) {
        valid(start < end || (inclusive && start == end))?;
        let seconds = end
            .seconds()
            .checked_sub(start.seconds())
            .ok_or(ContractError::Limit)?;
        if seconds > maximum_seconds || (seconds == maximum_seconds && end.nanos() > start.nanos())
        {
            return Err(ContractError::Limit);
        }
    }
    Ok(())
}

fn count(value: usize, max: usize) -> Result<()> {
    if value > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn collection<'a>(v: &'a Value, key: &str, max: usize) -> Result<&'a [Value]> {
    let values = v.required(key)?.array()?;
    count(values.len(), max)?;
    Ok(values)
}

fn region(s: Subject<'_>) -> Result<Region> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    Ok(region)
}

fn unique(rows: &[Value], key: &str) -> Result<()> {
    count(rows.len(), 256)?;
    for (i, row) in rows.iter().enumerate() {
        let value = row.required(key)?;
        for prior in rows.iter().take(i) {
            if value.with_text(|name| {
                prior
                    .required(key)?
                    .with_text(|old| old == name)
                    .map_err(ContractError::from)
            })?? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}
