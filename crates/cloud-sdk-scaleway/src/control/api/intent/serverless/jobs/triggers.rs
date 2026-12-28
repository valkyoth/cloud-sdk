use super::*;

pub(super) fn schedule(s: Subject<'_>, review: Schedule<'_>) -> Result<()> {
    hooks::cron(review.expression)?;
    timezone(review.timezone)?;
    confirm(
        required(s, "schedule")? == review.expression
            && required(s, "timezone")? == review.timezone,
    )?;
    for key in ["startup_command", "args"] {
        image::argv(s, key)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, review: JobChange<'_>) -> Result<()> {
    let expected = match (op, review) {
        ("CreateTrigger", JobChange::CreateTrigger(definition, name, review)) => {
            target(s, DEFINITION, definition)?;
            confirm(required(s, "name")? == name)?;
            review
        }
        ("UpdateTrigger", JobChange::UpdateTrigger(trigger, _, review)) => {
            target(s, "trigger_id", trigger)?;
            if s.get("cron_config").is_none() {
                hooks::cron(review.expression)?;
                return timezone(review.timezone);
            }
            review
        }
        ("DeleteTrigger", JobChange::DeleteTrigger(trigger)) => {
            return target(s, "trigger_id", trigger);
        }
        _ => return Err(ContractError::Intent),
    };
    schedule(nested(s, "cron_config")?, expected)
}

pub(super) fn returned(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    let Some(config) = result::present(data, key)? else {
        return if s.get(key).is_some() {
            Err(ContractError::Missing)
        } else {
            Ok(())
        };
    };
    config.required("schedule")?.with_text(hooks::cron)??;
    config.required("timezone")?.with_text(timezone)??;
    let input = if s.get(key).is_some() {
        let input = nested(s, key)?;
        result::returned(input, config, "schedule")?;
        result::returned(input, config, "timezone")?;
        input
    } else {
        Subject { fields: &[], ..s }
    };
    for name in ["startup_command", "args"] {
        image::observed_args(input, config, name)?;
    }
    protected_output(config)
}

pub(super) fn response(s: Subject<'_>, data: &Value, review: Option<JobChange<'_>>) -> Result<()> {
    result::entity(s, data, "trigger_id", "triggers")?;
    result::parent(s, data, DEFINITION)?;
    result::name_field(s, data)?;
    chronology(data, &["created_at", "updated_at"])?;
    protected_output(data)?;
    let config = data.required("cron_config")?;
    returned(s, data, "cron_config")?;
    if let Some(review) = review {
        let (definition, expected) = match review {
            JobChange::CreateTrigger(id, _, v) | JobChange::UpdateTrigger(_, id, v) => (id, v),
            _ => return Err(ContractError::Intent),
        };
        equal(data.required(DEFINITION)?, definition.as_str())?;
        equal(config.required("schedule")?, expected.expression)?;
        equal(config.required("timezone")?, expected.timezone)?;
    }
    Ok(())
}
