//! Autoscaling v1alpha2. This contract does not create load balancers or
//! backends; enabling healing delegates replacement of unhealthy instances.
use super::*;
use crate::identity::Zone;
use crate::wire::scalar::{Duration, Timestamp};
use ComputeEffect as Effect;
use autoscaling::v1alpha2::api::GetGroup;
use autoscaling::v1alpha2::api::{
    Group, GroupLoadBalancerConfiguration as Balancer, GroupScalingPolicy as Policy,
};

mod policy;
mod poll;
mod results;

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    project(s)?;
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    available(zone)?;
    let op = action(spec)?;
    match op {
        "ListAlerts" | "ListGroups" | "ListServers" | "GetGroup" => return Ok(()),
        "ListLogs" => return interval(log_time(s, "start_time")?, log_time(s, "end_time")?),
        _ => {}
    }
    let review = approval::review(s, spec, intent)?;
    let b = BodyFields(s.fields);
    b.check(s, review)?;
    let prior = match op {
        "CreateGroup" => {
            review.require(Effect::ManagedScaling)?;
            None
        }
        "UpdateGroup" | "RefreshGroup" | "DeleteGroup" => {
            let current = review.group.ok_or(ContractError::Intent)?.data()?;
            let group = s.path("group_id").ok_or(ContractError::Scope)?.text()?;
            same_group(&current, project(s)?, zone, group)?;
            let stable = current.get(Group::STATUS)?.required()?.inspect(|state| {
                state == "active" || state == "scaling_failure" && op != "RefreshGroup"
            })?;
            if !stable {
                return Err(ContractError::Intent);
            }
            if op == "DeleteGroup" {
                return review.require(Effect::Cascade);
            }
            if op == "RefreshGroup" || b.has("template_id") {
                review.require(Effect::Replace)?;
            }
            Some(current)
        }
        _ => return Err(ContractError::Route),
    };
    let (template, ceiling) = review.capacity.ok_or(ContractError::Intent)?;
    id(template)?;
    if ceiling == 0 {
        return Err(ContractError::Limit);
    }
    if b.has("template_id") {
        if b.require("template_id")? != template {
            return Err(ContractError::Scope);
        }
    } else {
        same(
            prior
                .as_ref()
                .ok_or(ContractError::Missing)?
                .get(Group::TEMPLATE_ID)?,
            template,
        )?;
    }
    let existing = match &prior {
        Some(group) => {
            if group.get(Group::CURRENT_SIZE)?.required()? > ceiling {
                return Err(ContractError::Limit);
            }
            Some(group.get(Group::SCALING_POLICY)?.required()?)
        }
        None => None,
    };
    policy::request(b.nested("scaling_policy_spec")?, existing, ceiling)?;
    if let Some(balance) = b.nested("load_balancer_configuration_spec")? {
        review.require(Effect::NetworkPolicy)?;
        balancer(balance, review, prior)?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    results::validate(s, action, data)
}

fn available(zone: Zone) -> Result<()> {
    // The pinned service availability table is narrower than its zone enum.
    if !matches!(zone, Zone::FrPar1 | Zone::FrPar2 | Zone::FrPar3) {
        return Err(ContractError::Route);
    }
    Ok(())
}

fn same(field: Presence<Observed<'_>>, expected: &str) -> Result<()> {
    field
        .required()?
        .inspect(|v| v == expected)?
        .then_some(())
        .ok_or(ContractError::Scope)
}

fn same_group(current: &View<'_, Group>, project: &str, zone: Zone, group: &str) -> Result<()> {
    same(current.get(Group::PROJECT_ID)?, project)?;
    same(current.get(Group::ZONE)?, zone.as_str())?;
    same(current.get(Group::ID)?, group)
}

fn log_time(s: Subject<'_>, field: &str) -> Result<Option<Timestamp>> {
    s.query(field)
        .map(|p| Ok(Timestamp::parse(p.text()?)?))
        .transpose()
}

fn interval(start: Option<Timestamp>, end: Option<Timestamp>) -> Result<()> {
    if matches!((start,end),(Some(a),Some(b)) if a > b) {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn duration(value: &str) -> Result<Duration> {
    let delay = Duration::parse(value)?;
    if value.starts_with('-') {
        return Err(ContractError::Value);
    }
    Ok(delay)
}

fn balancer(
    b: BodyFields<'_>,
    review: &ComputeIntent<'_>,
    prior: Option<View<'_, Group>>,
) -> Result<()> {
    let existing = match &prior {
        Some(group) => group.get(Group::LOAD_BALANCER_CONFIGURATION)?,
        None => Presence::Absent,
    };
    let unchanged = match b.text("load_balancer_id")? {
        Some("") => {
            if prior.is_none() || b.has("backends") || b.has("auto_healing") {
                return Err(ContractError::Combination);
            }
            return review.require(Effect::Replace);
        }
        Some(value) => match existing {
            Presence::Value(old) => old
                .get(Balancer::LOAD_BALANCER_ID)?
                .required()?
                .inspect(|id| id == value)?,
            _ => false,
        },
        None if !b.has("load_balancer_id") && !b.0.is_empty() => {
            let old = existing.required()?;
            old.get(Balancer::LOAD_BALANCER_ID)?
                .required()?
                .inspect(id)??;
            true
        }
        None => return Err(ContractError::Missing),
    };
    if prior.is_some() && (!unchanged || b.has("backends")) {
        review.require(Effect::Replace)?;
    }
    if !unchanged || b.has("backends") {
        let backends = b.array("backends")?;
        if backends.is_empty() {
            return Err(ContractError::Missing);
        }
        for (i, backend) in backends.iter().enumerate() {
            let entry = BodyFields::object(backend)?;
            let target = entry.require("backend_id")?;
            entry.require("address_family")?;
            for other in backends.iter().take(i) {
                if BodyFields::object(other)?.require("backend_id")? == target {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    if let Some(healing) = b.nested("auto_healing")? {
        let enabled = healing.flag("enabled").ok_or(ContractError::Missing)?;
        if enabled {
            // Unhealthy members can be replaced without a further local permit.
            review.require(Effect::Replace)?;
        }
        if let Some(value) = healing.text("grace_period")? {
            duration(value)?;
            if !enabled {
                return Err(ContractError::Combination);
            }
        }
    }
    Ok(())
}

/// Carry nanoseconds before validating the UTC calendar boundary.
fn ready_at(start: Timestamp, delay: Duration) -> Result<Timestamp> {
    let extra = u32::try_from(delay.nanos()).map_err(|_| ContractError::Value)?;
    let nanos = start
        .nanos()
        .checked_add(extra)
        .ok_or(ContractError::Limit)?;
    let seconds = start
        .seconds()
        .checked_add(delay.seconds())
        .and_then(|v| v.checked_add(i64::from(nanos / 1_000_000_000)))
        .ok_or(ContractError::Limit)?;
    Ok(Timestamp::new(seconds, nanos % 1_000_000_000)?)
}

impl ControlResponse<GetGroup> {
    /// Earliest instant after a scale-in cooldown, if both inputs were observed.
    /// This is not a forecast of the next actual scaling event.
    pub fn scale_in_ready_at(&self) -> Result<Option<Timestamp>> {
        let group = self.data()?;
        let policy = group.get(Group::SCALING_POLICY)?.required()?;
        cooldown(
            group.get(Group::LAST_SCALE_IN_AT)?,
            policy.get(Policy::SCALE_IN_COOLDOWN)?,
        )
    }

    /// Earliest instant after a scale-out cooldown, without rounding fractions.
    pub fn scale_out_ready_at(&self) -> Result<Option<Timestamp>> {
        let group = self.data()?;
        let policy = group.get(Group::SCALING_POLICY)?.required()?;
        cooldown(
            group.get(Group::LAST_SCALE_OUT_AT)?,
            policy.get(Policy::SCALE_OUT_COOLDOWN)?,
        )
    }
}

fn cooldown(
    at: Presence<Observed<'_>>,
    delay: Presence<Observed<'_>>,
) -> Result<Option<Timestamp>> {
    match (at, delay) {
        (Presence::Value(start), Presence::Value(period)) => Ok(Some(ready_at(
            start.inspect(Timestamp::parse)??,
            period.inspect(duration)??,
        )?)),
        _ => Ok(None),
    }
}
