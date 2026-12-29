use super::*;

pub(super) fn request(subject: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let action = spec.key.rsplit('/').next().ok_or(ContractError::Route)?;
    let account = subject.account();
    match spec.service.as_str() {
        "account" | "search" | "annotations" => {
            if account.organization().is_none() {
                return Err(ContractError::Scope);
            }
        }
        _ => return Ok(()),
    }
    for field in subject.fields {
        if let Part::Text(value) = &field.part
            && matches!(
                field.field.name,
                "name" | "contract_name" | "project_name" | "query"
            )
            && value.trim().is_empty()
        {
            return Err(ContractError::Value);
        }
        if field.field.location == Location::Path {
            crate::identity::ResourceId::new(field.part.text()?)
                .map_err(|_| ContractError::Value)?;
        }
    }
    if spec.method == Method::Patch
        && !subject
            .fields
            .iter()
            .any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    match action {
        "DeleteProject" | "DeleteProjectWithResources" => {
            let project = account.project().ok_or(ContractError::Scope)?;
            if account.organization().map(|org| org.as_str()) == Some(project.as_str()) {
                return Err(ContractError::Intent);
            }
            match (action, intent.approval) {
                ("DeleteProject", Approval::Removal(ProjectRemoval::Empty(id)))
                    if project == id => {}
                (
                    "DeleteProjectWithResources",
                    Approval::Removal(ProjectRemoval::WithResources { id, name }),
                ) if project == id
                    && subject
                        .get("project_name")
                        .ok_or(ContractError::Missing)?
                        .text()?
                        == name => {}
                _ => return Err(ContractError::Intent),
            }
        }
        "CreateContractSignature" | "ValidateContractSignature"
            if !matches!(intent.approval, Approval::Contract) =>
        {
            return Err(ContractError::Intent);
        }
        "ListProjects" | "SearchResources"
            if account.project().is_some() && subject.get("project_ids").is_none() =>
        {
            return Err(ContractError::Scope);
        }
        "CreateProject" if account.project().is_some() => return Err(ContractError::Scope),
        "SetProjectQualification" => {
            let Some(Part::Object(values)) = subject.get("qualification") else {
                return Err(ContractError::Missing);
            };
            if values.iter().all(|f| matches!(f.part, Part::Null)) {
                return Err(ContractError::Missing);
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn response(subject: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let account = subject.account();
    let action = spec.key.rsplit('/').next().ok_or(ContractError::Route)?;
    let check_org = |value: &Value| -> Result<()> {
        equal(
            value.required("organization_id")?,
            account.organization().ok_or(ContractError::Scope)?.as_str(),
        )
    };
    match spec.service.as_str() {
        "account" => match action {
            "ListProjects" | "ListContractSignatures" => {
                let name = if action == "ListProjects" {
                    "projects"
                } else {
                    "contract_signatures"
                };
                for item in data.required(name)?.array()? {
                    check_org(item)?;
                    let id = item.required("id")?;
                    check_srn(item)?;
                    if name == "projects" {
                        check_filter(subject, id)?;
                    }
                }
            }
            "SetProjectQualification" => echo(
                data.required("project_id")?,
                subject.path("project_id").ok_or(ContractError::Scope)?,
            )?,
            "DownloadContractSignature" => {
                data.required("content")?.with_text(|s| {
                    if s.is_empty() {
                        Err(ContractError::Missing)
                    } else {
                        Ok(())
                    }
                })??;
            }
            "CheckContractSignature" => {
                let created = data.required("created")?.boolean()?;
                let validated = data.required("validated")?.boolean()?;
                if !created && validated {
                    return Err(ContractError::Combination);
                }
            }
            _ => {
                check_org(data)?;
                let id = data.required("id")?;
                if let Some(expected) = subject
                    .path("project_id")
                    .or_else(|| subject.path("contract_signature_id"))
                {
                    echo(id, expected)?;
                }
                check_srn(data)?;
                if action == "DeleteProjectWithResources" {
                    echo(
                        data.required("name")?,
                        subject.get("project_name").ok_or(ContractError::Missing)?,
                    )?;
                }
            }
        },
        "search" => {
            for item in data.required("resources")?.array()? {
                check_org(item)?;
                item.required("id")?;
                if subject.get("project_ids").is_some() {
                    check_filter(subject, item.required("project_id")?)?;
                }
                if let Some(Part::Array(types)) = subject.query("types") {
                    let actual = item.required("type")?;
                    if !types.iter().any(|item| echo(actual, item).is_ok()) {
                        return Err(ContractError::Scope);
                    }
                }
            }
        }
        "annotations" => {
            let list = match action {
                "ListKeys" | "ListAllKeysAndValues" => Some("keys"),
                "ListBindings" => Some("bindings"),
                "ListValues" => Some("values"),
                _ => None,
            };
            let items = match list {
                None => core::slice::from_ref(data),
                Some(key) => data.required(key)?.array()?,
            };
            for item in items {
                let id = item.required("id")?;
                check_srn(item)?;
                for name in ["key_id", "value_id"] {
                    if let Some(input) = subject.path(name) {
                        echo(id, input)?;
                    }
                }
                if let Some(key) = subject
                    .query("key_id")
                    .or_else(|| input::find(subject.fields, Location::Body, "key_id"))
                {
                    echo(item.required("key_id")?, key)?;
                }
                if let Some(value) = subject
                    .query("value_id")
                    .or_else(|| input::find(subject.fields, Location::Body, "value_id"))
                {
                    echo(item.required("value")?.required("id")?, value)?;
                }
                if let Some(target) = subject.get("target_srn") {
                    echo(item.required("target_srn")?, target)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn check_filter(subject: Subject<'_>, id: &Value) -> Result<()> {
    if let Some(Part::Array(ids)) = subject.get("project_ids")
        && !ids.iter().any(|input| echo(id, input).is_ok())
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn check_srn(item: &Value) -> Result<()> {
    if let Some(srn) = item.get("srn")? {
        let id = item.required("id")?;
        srn.with_text(|s| {
            let name = crate::identity::Srn::parse(s).map_err(|_| ContractError::Value)?;
            equal(id, name.resource_id())
        })??;
    }
    Ok(())
}
