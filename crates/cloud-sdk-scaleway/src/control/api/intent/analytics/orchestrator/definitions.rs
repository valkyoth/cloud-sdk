use super::*;

pub(super) fn dsl(value: &str) -> Result<()> {
    // Opaque, independently approved instructions. Never parse YAML, fetch includes or run tasks.
    document(value, 131_072)?;
    valid(!value.trim().is_empty())
}

fn timeout(v: &str) -> Result<Duration> {
    let duration = Duration::parse(v)?;
    valid(duration > Duration::new(0, 0)? && duration <= Duration::new(86_400, 0)?)?;
    Ok(duration)
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Action<'_>) -> Result<()> {
    let settings = match (op, review) {
        (
            "CreateWorkflowDefinition",
            Action::Create {
                name,
                version,
                dsl: document,
                settings,
            },
        ) => {
            valid((3..=50).contains(&name.len()))?;
            confirm(required(s, "name")? == name)?;
            let initial = nested(s, "workflow_version")?;
            confirm(
                required(initial, "name")? == version
                    && required(initial, "workflow_dsl")? == document,
            )?;
            dsl(document)?;
            settings
        }
        ("UpdateWorkflowDefinition", Action::Update(source, settings)) => {
            target(s, DEFINITION, source.definition)?;
            settings
        }
        ("DeleteWorkflowDefinition", Action::DeleteDefinition(definition)) => {
            return target(s, DEFINITION, definition);
        }
        (
            "UpdateWorkflowVersion",
            Action::EditVersion {
                source,
                dsl: replacement,
                ..
            },
        ) => {
            target(s, VERSION, source.version)?;
            confirm(optional(s, "workflow_dsl")? == replacement)?;
            if let Some(version) = replacement {
                dsl(version)?;
            }
            return Ok(());
        }
        _ => return Err(ContractError::Intent),
    };
    confirm(optional(s, "workflow_timeout")? == settings.timeout)?;
    if let Some(limit) = settings.timeout {
        timeout(limit)?;
    }
    schedule::check(s, settings.schedule)?;
    environment::check(s, settings.variables)
}

fn version(data: &Value) -> Result<bool> {
    response::protected(data)?;
    data.required("id")?.with_text(id)??;
    data.required("name")?.with_text(label)??;
    let current = data.required("is_current")?.boolean()?;
    response::chronology(data, &["created_at", "updated_at", "deleted_at"])?;
    if current {
        valid(response::present(data, "deleted_at")?.is_none())?;
    }
    if let Some(yaml) = response::present(data, "workflow_dsl")? {
        yaml.with_text(dsl)??;
    }
    if let Some(description) = response::present(data, "description")? {
        description.with_text(|v| document(v, 4096))??;
    }
    Ok(current)
}

fn returned(s: Subject<'_>, data: &Value) -> Result<()> {
    for field in ["name", "description", "workflow_dsl"] {
        response::returned(s, data, field)?;
    }
    Ok(())
}

pub(super) fn edited(s: Subject<'_>, data: &Value, review: Action<'_>) -> Result<()> {
    let Action::EditVersion {
        source, current, ..
    } = review
    else {
        return Err(ContractError::Intent);
    };
    equal(data.required("id")?, source.version.as_str())?;
    if let Some(parent) = response::present(data, DEFINITION)? {
        equal(parent, source.definition.as_str())?;
    }
    scope(version(data)? == current && response::present(data, "deleted_at")?.is_none())?;
    returned(s, data)
}

pub(super) fn definition(s: Subject<'_>, data: &Value, review: Option<Action<'_>>) -> Result<()> {
    response::entity(s, data, "workflow-definitions", DEFINITION)?;
    response::project(s, data)?;
    response::named(s, data)?;
    dates(s, data)?;
    let creating = matches!(review, Some(Action::Create { .. }));
    schedule::returned(s, data, creating)?;
    environment::returned(s, data, false)?;
    if let Some(limit) = response::present(data, "workflow_timeout")? {
        let actual = limit.with_text(timeout)??;
        if let Some(expected) = optional(s, "workflow_timeout")? {
            scope(actual == timeout(expected)?)?;
        }
    } else if s.get("workflow_timeout").is_some() {
        return Err(ContractError::Missing);
    }
    if let Some(info) = response::present(data, "last_run")? {
        info.required(RUN)?.with_text(id)??;
        info.required("status")?.with_text(|v| text(v, 64))??;
        filter(s, "statuses", info, "status")?;
    } else if s.query("statuses").is_some() {
        return Err(ContractError::Missing);
    }
    // Lists may omit version history. A returned history must select one live version.
    if data.get("versions")?.is_none() && review.is_none() && s.path(DEFINITION).is_none() {
        return Ok(());
    }
    let mut selected = None;
    for row in response::collection(data, "versions", "id", 64)? {
        if version(row)? && selected.replace(row).is_some() {
            return Err(ContractError::Duplicate);
        }
    }
    let current = selected.ok_or(ContractError::Missing)?;
    match review {
        Some(Action::Create { .. }) => returned(nested(s, "workflow_version")?, current),
        Some(Action::Update(source, _)) => equal(current.required("id")?, source.version.as_str()),
        None => Ok(()),
        _ => Err(ContractError::Intent),
    }
}
