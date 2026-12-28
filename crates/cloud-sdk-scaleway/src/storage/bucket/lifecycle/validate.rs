use super::*;

fn timing(t: Timing, allow_zero: bool) -> Result<()> {
    match t {
        Timing::Days(d) if (allow_zero || d > 0) && i32::try_from(d).is_ok() => Ok(()),
        Timing::Date(d) if d.nanos() == 0 && d.seconds().rem_euclid(86400) == 0 => Ok(()),
        _ => Err(Error::Input),
    }
}

fn older(v: Noncurrent) -> Result<()> {
    if v.keep.is_some_and(|n| !(1..=100).contains(&n)) {
        return Err(Error::Input);
    }
    timing(Timing::Days(v.days), false)
}

fn before(a: Timing, b: Timing) -> bool {
    match (a, b) {
        (Timing::Days(a), Timing::Days(b)) => a < b,
        (Timing::Date(a), Timing::Date(b)) => a < b,
        _ => false,
    }
}

pub(super) fn rules(items: &[LifecycleRule]) -> Result<()> {
    if !(1..=1000).contains(&items.len()) {
        return Err(Error::Limit);
    }
    for (i, rule) in items.iter().enumerate() {
        if let Some(id) = &rule.id
            && (id.as_str().is_empty()
                || id.as_str().chars().count() > 255
                || items.iter().take(i).any(|p| p.id == rule.id))
        {
            return Err(Error::Input);
        }
        let filter = &rule.filter;
        if filter
            .prefix
            .as_ref()
            .is_some_and(|p| p.as_str().len() > 1024)
        {
            return Err(Error::Input);
        }
        tags::validate(&filter.tags, 10)?;
        if !filter.tags.is_empty()
            && (rule.abort_after_days.is_some()
                || rule.expiration == Some(Expiration::DeleteMarker))
        {
            return Err(Error::Unsupported);
        }
        if rule.abort_after_days.is_none()
            && rule.expiration.is_none()
            && rule.transitions.is_empty()
            && rule.noncurrent_expiration.is_none()
            && rule.noncurrent_transitions.is_empty()
        {
            return Err(Error::Input);
        }
        if let Some(d) = rule.abort_after_days {
            timing(Timing::Days(d), false)?;
        }
        if let Some(Expiration::At(t)) = rule.expiration {
            timing(t, false)?;
        }
        if let Some(v) = rule.noncurrent_expiration {
            older(v)?;
        }
        if rule.transitions.len() > 2 || rule.noncurrent_transitions.len() > 2 {
            return Err(Error::Limit);
        }
        let mut last = None;
        for t in &rule.transitions {
            timing(t.at, true)?;
            if last.is_some_and(|p: Transition| {
                p.tier != Tier::OneZone || t.tier != Tier::Glacier || !before(p.at, t.at)
            }) || matches!(rule.expiration,Some(Expiration::At(end)) if !before(t.at,end))
            {
                return Err(Error::Input);
            }
            last = Some(*t);
        }
        let mut last = None;
        for t in &rule.noncurrent_transitions {
            older(t.after)?;
            if last.is_some_and(|p: NoncurrentTransition| {
                p.tier != Tier::OneZone || t.tier != Tier::Glacier || p.after.days >= t.after.days
            }) || rule
                .noncurrent_expiration
                .is_some_and(|v| t.after.days >= v.days)
            {
                return Err(Error::Input);
            }
            last = Some(*t);
        }
    }
    Ok(())
}
