use super::*;
use limits_api::{
    ConsumptionLimits as Unit, ConsumptionLimitsResponse as Row, Limit,
    ListConsumptionLimitsResponse,
};

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    if let Some(model) = s.get("model_id") {
        token(model.text()?)?;
    }
    if op == ListConsumptionLimits::ID {
        return selection(s);
    }
    expected(s).map(|_| ())
}

#[derive(Clone, Copy, PartialEq)]
struct Budget {
    enabled: bool,
    value: i64,
    // A disable with no value can retain the previous amount or return zero.
    allow_reset: bool,
}

impl Budget {
    fn read(value: View<'_, Limit>) -> Result<Self> {
        let amount = value.get(Limit::VALUE)?.required()?;
        valid(amount >= 0)?;
        Ok(Self {
            enabled: value.get(Limit::ENABLED)?.required()?,
            value: amount,
            allow_reset: false,
        })
    }

    fn patch(&mut self, data: &Part<'_>) -> Result<()> {
        let fields = object(data)?;
        self.enabled = boolean(required(fields, "enabled")?)?;
        if let Some(value) = field(fields, "value") {
            self.value = i64::try_from(value.integer()?).map_err(|_| ContractError::Value)?;
            valid(self.value >= 0)?;
        } else if self.enabled {
            return Err(ContractError::Missing);
        } else {
            self.allow_reset = true;
        }
        Ok(())
    }

    fn accepts(self, returned: Self) -> bool {
        self.enabled == returned.enabled
            && (self.value == returned.value || self.allow_reset && returned.value == 0)
    }
}

#[derive(Clone, Copy)]
struct Quota {
    organization: i64,
    project: Budget,
    daily: Budget,
    monthly: Budget,
}

impl Quota {
    fn check(&self) -> Result<()> {
        valid(self.organization >= 0)?;
        valid(!self.project.enabled || self.project.value <= self.organization)
    }

    fn read(unit: View<'_, Unit>) -> Result<Self> {
        let value = Self {
            organization: unit.get(Unit::ORGANIZATION_RATE_LIMIT)?.required()?,
            project: Budget::read(unit.get(Unit::PROJECT_RATE_LIMIT)?.required()?)?,
            daily: Budget::read(unit.get(Unit::USER_DAILY_BUDGET)?.required()?)?,
            monthly: Budget::read(unit.get(Unit::USER_MONTHLY_BUDGET)?.required()?)?,
        };
        value.check()?;
        Ok(value)
    }

    fn patch(&mut self, fields: &[Assigned<'_>]) -> Result<()> {
        let mut edited = false;
        for (key, budget) in [
            ("project_rate_limit", &mut self.project),
            ("user_daily_budget", &mut self.daily),
            ("user_monthly_budget", &mut self.monthly),
        ] {
            if let Some(value) = field(fields, key) {
                budget.patch(value)?;
                edited = true;
            }
        }
        if !edited {
            return Err(ContractError::Missing);
        }
        self.check()
    }

    fn accepts(self, actual: Self) -> bool {
        self.organization == actual.organization
            && self.project.accepts(actual.project)
            && self.daily.accepts(actual.daily)
            && self.monthly.accepts(actual.monthly)
    }
}

#[derive(Default)]
struct Policy {
    token: Option<Quota>,
    audio: Option<Quota>,
}

impl Policy {
    fn unit(&mut self, unit: &str) -> Result<&mut Option<Quota>> {
        match unit {
            "token" => Ok(&mut self.token),
            "audio_second" => Ok(&mut self.audio),
            _ => Err(ContractError::Value),
        }
    }

    fn read(row: &View<'_, Row>) -> Result<Self> {
        let limits = row.get(Row::LIMITS)?.required()?;
        bound(limits.len(), 2)?;
        valid(!limits.is_empty())?;
        let mut policy = Self::default();
        for entry in limits.iter() {
            let item = entry?;
            item.get(Unit::PROCESSING_UNIT)?
                .required()?
                .inspect(|name| {
                    let slot = policy.unit(name)?;
                    if slot.replace(Quota::read(item)?).is_some() {
                        return Err(ContractError::Duplicate);
                    }
                    Ok(())
                })??;
        }
        Ok(policy)
    }

    fn compare(self, actual: Self) -> Result<()> {
        for (want, got) in [(self.token, actual.token), (self.audio, actual.audio)] {
            exact(match (want, got) {
                (Some(a), Some(b)) => a.accepts(b),
                (None, None) => true,
                _ => false,
            })?;
        }
        Ok(())
    }
}

fn expected(s: Subject<'_>) -> Result<Policy> {
    let Review::Limits {
        current,
        project: target,
        model,
        changes,
    } = review(s.intent)?
    else {
        return Err(ContractError::Intent);
    };
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    exact(target == project(s)?)?;
    exact(model == text(s, "model_id")?)?;
    let rows = current
        .data()?
        .get(ListConsumptionLimitsResponse::CONSUMPTION_LIMITS)?
        .required()?;
    let mut matched = None;
    for row in rows.iter() {
        let row = row?;
        if row
            .get(Row::MODEL_ID)?
            .required()?
            .inspect(|v| v == model)?
            && row
                .get(Row::PROJECT_ID)?
                .required()?
                .inspect(|v| v == target.as_str())?
        {
            same(row.get(Row::ORGANIZATION_ID)?.required()?, org.as_str())?;
            if matched.replace(Policy::read(&row)?).is_some() {
                return Err(ContractError::Duplicate);
            }
        }
    }
    let mut policy = matched.ok_or(ContractError::Scope)?;
    let patch = array(required(s.fields, "limits")?)?;
    valid(!patch.is_empty())?;
    bound(patch.len(), 2)?;
    consent(changes.len() == patch.len())?;
    let mut previous = None;
    for (part, approved) in patch.iter().zip(changes) {
        let fields = object(part)?;
        consent(core::ptr::eq(fields, approved.values.as_slice()))?;
        let key = required(fields, "processing_unit")?.text()?;
        if previous.replace(key) == Some(key) {
            return Err(ContractError::Duplicate);
        }
        policy
            .unit(key)?
            .as_mut()
            .ok_or(ContractError::Combination)?
            .patch(fields)?;
    }
    Ok(policy)
}

fn validate(s: Subject<'_>, data: &Value) -> Result<Policy> {
    check_account(s.account(), data)?;
    data.required("organization_id")?;
    let project = data.required("project_id")?;
    let model = data.required("model_id")?;
    model.with_text(token)??;
    if let Some(expected) = s.get("model_id") {
        echo(model, expected)?;
    }
    if let Some(srn) = data.get("srn")? {
        srn.with_text(|v| {
            let (project_id, name) = v
                .strip_prefix("srn://generative-apis.scw.eu/projects/")
                .and_then(|path| path.strip_suffix("/consumption-limit"))
                .and_then(|path| path.split_once("/models/"))
                .ok_or(ContractError::Value)?;
            equal(project, project_id)?;
            equal(model, name)
        })??;
    }
    Policy::read(&View::new(data)?)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if op == SetConsumptionLimits::ID {
        return expected(s)?.compare(validate(s, data)?);
    }
    let rows = page(s, data, "consumption_limits", None)?;
    for (index, row) in rows.iter().enumerate() {
        validate(s, row)?;
        for other in rows.iter().take(index) {
            let mut same_key = true;
            for key in ["organization_id", "project_id", "model_id"] {
                let prior = other.required(key)?;
                same_key &= row
                    .required(key)?
                    .with_text(|x| prior.with_text(|y| y == x))??;
            }
            if same_key {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}
