//! Durations are protobuf seconds strings, never floating-point estimates.
use super::*;

/// Independent booking constraints for a bookable platform. Check actual
/// availability, planning window and cancellation terms before review.
#[derive(Clone, Copy)]
pub struct QaasBooking<'a> {
    /// Selected bookable platform.
    pub platform: ResourceId<'a>,
    /// Earliest permitted start, already adjusted for scheduling lead time.
    pub earliest: Timestamp,
    /// Latest permitted start.
    pub latest: Timestamp,
    /// Observed minimum slot length.
    pub minimum: Duration,
    /// Observed maximum slot length.
    pub maximum: Duration,
    /// Unused organization slots for the relevant day.
    pub remaining_day: u32,
    /// Unused organization slots for the relevant week.
    pub remaining_week: u32,
}

pub(super) fn interval(value: &str) -> Result<Duration> {
    let d = Duration::parse(value)?;
    if d.seconds() < 0 || d.nanos() < 0 {
        return Err(ContractError::Value);
    }
    Ok(d)
}

fn positive(d: Duration) -> Result<()> {
    if d <= Duration::new(0, 0)? {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn submitted(s: Subject<'_>, key: &str) -> Result<Option<Duration>> {
    body(s, key).map(|p| interval(p.text()?)).transpose()
}

pub(super) fn observed(v: &Value, key: &str) -> Result<Option<Duration>> {
    present(v, key)?.map(|t| t.with_text(interval)?).transpose()
}

pub(super) fn stamp(v: &Value, key: &str) -> Result<Option<Timestamp>> {
    present(v, key)?
        .map(|t| Ok(t.with_text(Timestamp::parse)??))
        .transpose()
}

pub(super) fn chronology(v: &Value, names: &[&str]) -> Result<()> {
    let mut previous = None;
    for name in names {
        if let Some(value) = stamp(v, name)? {
            if previous.is_some_and(|earlier| earlier > value) {
                return Err(ContractError::Value);
            }
            previous = Some(value);
        }
    }
    Ok(())
}

fn nanos(seconds: i64, subseconds: impl Into<i128>) -> Result<i128> {
    i128::from(seconds)
        .checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(subseconds.into()))
        .ok_or(ContractError::Limit)
}

fn length(value: Duration) -> Result<i128> {
    nanos(value.seconds(), value.nanos())
}

fn elapsed(started: Timestamp, finished: Timestamp) -> Result<i128> {
    nanos(finished.seconds(), finished.nanos())?
        .checked_sub(nanos(started.seconds(), started.nanos())?)
        .ok_or(ContractError::Limit)
}

fn zone(value: &str) -> Result<()> {
    text(value, 128)?;
    if value.split('/').any(|piece| {
        piece.is_empty()
            || !piece
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'-'))
    }) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn booking(v: &Value) -> Result<()> {
    if let Some(tz) = present(v, "time_zone")? {
        checked(tz, zone)?
    }
    let start = stamp(v, "started_at")?;
    let end = stamp(v, "finished_at")?;
    match (start, end) {
        (Some(a), Some(b)) if a < b => (),
        (None, None) => (),
        _ => return Err(ContractError::Combination),
    }
    chronology(v, &["created_at", "updated_at"])
}

fn demand(fields: Object<'_>, proof: QaasBooking<'_>, runtime: Duration) -> Result<()> {
    if let Some(description) = fields.get("description") {
        text(description.text()?, 4096)?
    }
    if let Some(tz) = fields.get("time_zone") {
        zone(tz.text()?)?
    }
    let start = Timestamp::parse(fields.text("started_at")?)?;
    let end = Timestamp::parse(fields.text("finished_at")?)?;
    if end <= start {
        return Err(ContractError::Combination);
    }
    let span = elapsed(start, end)?;
    positive(proof.minimum)?;
    if proof.remaining_day == 0
        || proof.remaining_week == 0
        || !(proof.earliest..=proof.latest).contains(&start)
        || span < length(proof.minimum)?
        || span > length(proof.maximum)?
        || length(runtime)? > span
    {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn within(value: Duration, r: &QaasReview<'_>) -> Result<()> {
    positive(value)?;
    if value > r.limit.ok_or(ContractError::Intent)? {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn job(s: Subject<'_>, r: &QaasReview<'_>) -> Result<()> {
    within(interval(required(s, "max_duration")?)?, r)
}

pub(super) fn pair(maximum: Duration, idle: Option<Duration>) -> Result<()> {
    positive(maximum)?;
    if let Some(idle) = idle {
        positive(idle)?;
        if idle > maximum {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

pub(super) fn session(s: Subject<'_>, r: &QaasReview<'_>, update: bool) -> Result<()> {
    let maximum = submitted(s, "max_duration")?;
    let idle = submitted(s, "max_idle_duration")?;
    let (maximum, idle) = if update {
        let (old, old_idle) = r.previous.ok_or(ContractError::Intent)?;
        pair(old, old_idle)?;
        (maximum.unwrap_or(old), idle.or(old_idle))
    } else {
        (maximum.ok_or(ContractError::Missing)?, idle)
    };
    within(maximum, r)?;
    pair(maximum, idle)?;
    match (body(s, "booking_demand"), r.booking) {
        (Some(value), Some(slot)) if !update => {
            scoped(required(s, "platform_id")?, slot.platform)?;
            demand(Object::new(value)?, slot, maximum)
        }
        (None, None) => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn session_reply(s: Subject<'_>, v: &Value, op: &str) -> Result<()> {
    let maximum = observed(v, "max_duration")?;
    let idle = observed(v, "max_idle_duration")?;
    if let Some(maximum) = maximum {
        pair(maximum, idle)?
    } else if let Some(idle) = idle {
        positive(idle)?
    }
    if matches!(op, "CreateSession" | "UpdateSession") {
        let r = review::current(s)?;
        let maximum = maximum.ok_or(ContractError::Missing)?;
        within(maximum, r)?;
        let old = r.previous;
        let expected = submitted(s, "max_duration")?.or(old.map(|(max, _)| max));
        let expected_idle = submitted(s, "max_idle_duration")?.or(old.and_then(|(_, idle)| idle));
        if expected != Some(maximum)
            || (expected_idle.is_some() || op == "UpdateSession") && expected_idle != idle
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
