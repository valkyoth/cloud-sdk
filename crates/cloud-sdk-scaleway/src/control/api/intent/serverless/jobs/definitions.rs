use super::*;

pub(super) const MAX_RETRIES: u32 = 10;
const MAX_TIMEOUT: i64 = 86_400;
const LIMITS: [(&str, u32, u32); 3] = [
    ("cpu_limit", 1, 16_000),
    ("memory_limit", 128, 32_768),
    ("local_storage_capacity", 1, 1_048_576),
];

pub(super) fn commands(s: Subject<'_>) -> Result<()> {
    // Alpha2 would silently discard the deprecated command in this combination.
    if let Some(command) = optional(s, "command")? {
        if s.get("startup_command").is_some() {
            return Err(ContractError::Combination);
        }
        if !command.is_empty() {
            text(command, 4096)?;
        }
    }
    for field in ["startup_command", "args"] {
        image::argv(s, field)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, review: JobChange<'_>) -> Result<()> {
    let policy = match (op, review) {
        ("CreateJobDefinition", JobChange::Create(name, settings)) => {
            confirm(required(s, "name")? == name)?;
            settings
        }
        ("UpdateJobDefinition", JobChange::Update(definition, settings)) => {
            target(s, DEFINITION, definition)?;
            settings
        }
        ("DeleteJobDefinition", JobChange::Delete(definition)) => {
            return target(s, DEFINITION, definition);
        }
        _ => return Err(ContractError::Intent),
    };
    confirm(
        number(s, "cpu_limit")? == policy.cpu
            && number(s, "memory_limit")? == policy.memory
            && number(s, "local_storage_capacity")? == policy.storage
            && optional(s, "image_uri")? == policy.image
            && optional(s, "job_timeout")? == policy.timeout,
    )?;
    for (field, low, high) in LIMITS {
        if let Some(v) = number(s, field)? {
            valid((low..=high).contains(&v))?;
        }
    }
    if let Some(image) = policy.image {
        image::reference(s, image)?;
    }
    if let Some(ttl) = policy.timeout {
        timeout(ttl, MAX_TIMEOUT)?;
    }
    if let Some(count) = policy.retries {
        valid(count <= MAX_RETRIES)?;
        confirm(number(nested(s, "retry_policy")?, "max_retries")? == Some(count))?;
    } else {
        confirm(s.get("retry_policy").is_none())?;
    }
    if let Some(schedule) = policy.schedule {
        triggers::schedule(nested(s, "cron_schedule")?, schedule)?;
    } else {
        confirm(s.get("cron_schedule").is_none())?;
    }
    commands(s)?;
    environment::plain(s, policy.variables)
}

pub(super) fn resources(
    s: Subject<'_>,
    data: &Value,
    definition: bool,
    second: bool,
) -> Result<()> {
    for (field, low, high) in LIMITS {
        if let Some(value) = result::present(data, field)? {
            valid((u64::from(low)..=u64::from(high)).contains(&validation::unsigned(value)?))?;
        } else if definition && (second || field != "local_storage_capacity") {
            return Err(ContractError::Missing);
        }
        result::returned(s, data, field)?;
    }
    for field in ["startup_command", "args"] {
        image::observed_args(s, data, field)?;
    }
    if let Some(command) = result::present(data, "command")? {
        command.with_text(|v| if v.is_empty() { Ok(()) } else { text(v, 4096) })??;
    }
    result::returned(s, data, "command")?;
    protected_output(data)?;
    if definition {
        return environment::returned_plain(s, data);
    }
    // A run can include inherited keys as well as the explicit overrides.
    environment::returned_plain(Subject { fields: &[], ..s }, data)?;
    if let Some(Part::Map(expected)) = s.get("environment_variables") {
        let actual = data.required("environment_variables")?;
        for (k, v) in expected {
            echo(actual.required(k)?, v)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value, second: bool) -> Result<()> {
    result::entity(s, data, DEFINITION, "job-definitions")?;
    equal(
        data.required("project_id")?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    result::name_field(s, data)?;
    chronology(data, &["created_at", "updated_at"])?;
    resources(s, data, true, second)?;
    data.required("image_uri")?
        .with_text(|v| image::reference(s, v))??;
    result::returned(s, data, "image_uri")?;
    result::returned(s, data, "description")?;
    result::duration(s, data, "job_timeout", MAX_TIMEOUT)?;
    triggers::returned(s, data, "cron_schedule")?;
    if let Some(config) = result::present(data, "retry_policy")? {
        valid(second)?;
        let count = validation::unsigned(config.required("max_retries")?)?;
        valid(count <= u64::from(MAX_RETRIES))?;
        if s.get("retry_policy").is_some() {
            result::returned(nested(s, "retry_policy")?, config, "max_retries")?;
        } else if s.get("project_id").is_some() && s.get("image_uri").is_some() {
            // An omitted retry policy on creation is not authorization for paid retries.
            valid(count == 0)?;
        }
    } else if s.get("retry_policy").is_some() {
        return Err(ContractError::Missing);
    }
    Ok(())
}
