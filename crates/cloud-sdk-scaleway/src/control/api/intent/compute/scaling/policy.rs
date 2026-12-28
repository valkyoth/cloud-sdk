use super::*;
use autoscaling::v1alpha2::api::GroupScalingPolicyScalingPolicyFixedSizeOutput as Fixed;

#[derive(Clone, Copy)]
pub(super) struct Limits {
    low: u32,
    pub(super) high: u32,
    fixed: Option<u32>,
}

impl Limits {
    fn check(self) -> Result<()> {
        if self.low > self.high
            || self.fixed.is_some_and(|n| !self.contains(n))
            || self.fixed.is_none() && self.high == 0
        {
            return Err(ContractError::Combination);
        }
        Ok(())
    }

    pub(super) fn contains(self, target: u32) -> bool {
        (self.low..=self.high).contains(&target) && self.fixed.is_none_or(|n| n == target)
    }

    fn step(self, step: u32) -> Result<()> {
        if step == 0 || self.low.checked_add(step).is_none_or(|n| n > self.high) {
            return Err(ContractError::Combination);
        }
        Ok(())
    }
}

pub(super) fn request(
    changes: Option<BodyFields<'_>>,
    prior: Option<View<'_, Policy>>,
    ceiling: u32,
) -> Result<()> {
    let old = match &prior {
        Some(view) => Some(Limits {
            low: view.get(Policy::MINIMUM_SIZE)?.required()?,
            high: view.get(Policy::MAXIMUM_SIZE)?.required()?,
            fixed: match view.get(Policy::FIXED_SIZE)? {
                Presence::Value(size) => Some(size.get(Fixed::SIZE)?.required()?),
                _ => None,
            },
        }),
        None => None,
    };
    let limits = if let Some(b) = changes {
        if b.0.is_empty() || b.0.iter().any(|pair| matches!(pair.part, Part::Null)) {
            return Err(ContractError::Missing);
        }
        let fixed = if let Some(size) = b.nested("fixed_size")? {
            Some(required(size, "size")?)
        } else if let Some(target) = b.nested("cpu_target")?.or(b.nested("memory_target")?) {
            percentage(required(target, "target_avg_percent")?)?;
            None
        } else {
            // A partial update may keep the existing policy, never invent a target.
            old.ok_or(ContractError::Missing)?.fixed
        };
        let limits = Limits {
            low: number(b, "minimum_size")?
                .or(old.map(|p| p.low))
                .or(fixed)
                .ok_or(ContractError::Missing)?,
            high: number(b, "maximum_size")?
                .or(old.map(|p| p.high))
                .or(fixed)
                .ok_or(ContractError::Missing)?,
            fixed,
        };
        limits.check()?;
        for field in ["scale_in_cooldown", "scale_out_cooldown"] {
            if let Some(text) = b.text(field)? {
                duration(text)?;
            }
        }
        for (field, existing) in [
            ("scale_in_step", Policy::SCALE_IN_STEP),
            ("scale_out_step", Policy::SCALE_OUT_STEP),
        ] {
            if let Some(n) = number(b, field)? {
                limits.step(n)?;
            } else if fixed.is_none()
                && let Some(view) = &prior
                && let Presence::Value(n) = view.get(existing)?
            {
                limits.step(n)?;
            }
        }
        limits
    } else {
        old.ok_or(ContractError::Missing)?
    };
    if limits.high > ceiling {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn percentage(n: u32) -> Result<()> {
    (1..=100)
        .contains(&n)
        .then_some(())
        .ok_or(ContractError::Value)
}

fn number(b: BodyFields<'_>, field: &str) -> Result<Option<u32>> {
    b.number(field)?
        .map(|n| u32::try_from(n).map_err(|_| ContractError::Value))
        .transpose()
}

fn required(b: BodyFields<'_>, field: &str) -> Result<u32> {
    number(b, field)?.ok_or(ContractError::Missing)
}

pub(super) fn count(v: &Value, field: &str) -> Result<u32> {
    u32::try_from(validation::unsigned(v.required(field)?)?).map_err(|_| ContractError::Value)
}

pub(super) fn observed(policy: &Value) -> Result<Limits> {
    let fixed = optional(policy, "fixed_size")?;
    let cpu = optional(policy, "cpu_target")?;
    let memory = optional(policy, "memory_target")?;
    let fixed = match (fixed, cpu, memory) {
        (Some(size), None, None) => Some(count(size, "size")?),
        (None, Some(target), None) | (None, None, Some(target)) => {
            percentage(count(target, "target_avg_percent")?)?;
            None
        }
        _ => return Err(ContractError::Combination),
    };
    let limits = Limits {
        low: count(policy, "minimum_size")?,
        high: count(policy, "maximum_size")?,
        fixed,
    };
    limits.check()?;
    for field in ["scale_in_step", "scale_out_step"] {
        if policy.get(field)?.is_some() && fixed.is_none() {
            limits.step(count(policy, field)?)?;
        }
    }
    Ok(limits)
}
