use super::*;

fn quota(value: RegistryQuota) -> Result<()> {
    if value
        .used
        .checked_add(1)
        .is_none_or(|next| next > value.maximum)
    {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn name(subject: Subject<'_>, expected: &str) -> Result<()> {
    if subject.get("name").ok_or(ContractError::Missing)?.text()? != expected {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn key(subject: Subject<'_>, action: &str, expected: Option<&str>) -> Result<()> {
    let field = if action.ends_with("Registry") {
        "default_kms_key_id"
    } else {
        "kms_key_id"
    };
    let actual = subject.get(field).map(Part::text).transpose()?;
    if let Some(value) = actual {
        names::key(value)?;
    }
    if actual != expected {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn selection(
    subject: Subject<'_>,
    field: &str,
    expected: &[&str],
    validate: fn(&str) -> Result<()>,
) -> Result<()> {
    let Some(Part::Array(values)) = subject.query(field) else {
        return Err(ContractError::Missing);
    };
    if values.is_empty() {
        return Err(ContractError::Missing);
    }
    if values.len() > 100 {
        return Err(ContractError::Limit);
    }
    if values.len() != expected.len() {
        return Err(ContractError::Intent);
    }
    for (index, (value, reviewed)) in values.iter().zip(expected).enumerate() {
        let text = value.text()?;
        validate(text)?;
        if text != *reviewed {
            return Err(ContractError::Intent);
        }
        if expected.iter().take(index).any(|s| *s == text) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn check(
    subject: Subject<'_>,
    action: &str,
    artifact: bool,
    change: Change<'_>,
) -> Result<()> {
    use RegistryVisibility::*;
    match (artifact, action, change) {
        (
            _,
            "ListNamespaces" | "GetNamespace" | "ListImages" | "GetImage" | "ListTags" | "GetTag"
            | "GetRegistry" | "ListRegistries" | "GetRepository" | "ListRepositories"
            | "GetArtifact" | "ListArtifacts",
            Change::Observe,
        ) => Ok(()),
        (
            false,
            "CreateNamespace",
            Change::CreateNamespace {
                name: expected,
                public,
                quota: budget,
            },
        ) => {
            name(subject, expected)?;
            if matches!(subject.get("is_public"), Some(Part::Bool(true))) != public {
                return Err(ContractError::Intent);
            }
            // The pinned v1 quickstart cautions one namespace per region.
            if budget.used != 0 {
                return Err(ContractError::Limit);
            }
            quota(budget)
        }
        (
            true,
            "CreateRegistry" | "CreateNamespace",
            Change::Provision {
                name: expected,
                key: reviewed,
                quota: budget,
            },
        ) => {
            name(subject, expected)?;
            key(subject, action, reviewed)?;
            quota(budget)
        }
        (
            true,
            "CreateArtifactTag",
            Change::CreateTag {
                name: expected,
                quota: budget,
            },
        ) => {
            name(subject, expected)?;
            quota(budget)
        }
        (false, "UpdateImage", Change::Visibility(visibility)) => {
            let value = subject
                .get("visibility")
                .ok_or(ContractError::Missing)?
                .text()?;
            match (visibility, value) {
                (Public, "public") | (Private, "private") | (Inherit, "inherit") => Ok(()),
                (_, "visibility_unknown") => Err(ContractError::Value),
                _ => Err(ContractError::Intent),
            }
        }
        (false, "UpdateNamespace", Change::Visibility(visibility)) => {
            match (visibility, subject.get("is_public")) {
                (Public, Some(Part::Bool(true)))
                | (Private, Some(Part::Bool(false)))
                | (Reset, Some(Part::Null)) => Ok(()),
                _ => Err(ContractError::Intent),
            }
        }
        (true, "UpdateRegistry" | "UpdateNamespace", Change::SetKey(expected)) => {
            key(subject, action, Some(expected))
        }
        (_, "UpdateRegistry" | "UpdateNamespace", Change::Description) => {
            if subject.get("description").is_none() {
                return Err(ContractError::Missing);
            }
            if subject.get("is_public").is_some() {
                return Err(ContractError::Intent);
            }
            key(subject, action, None)
        }
        (
            _,
            "DeleteNamespace" | "DeleteImage" | "DeleteRegistry" | "DeleteRepository",
            Change::DeleteTree,
        ) => Ok(()),
        (false, "DeleteTag", Change::DeleteTag { force }) if matches!(subject.query("force"),Some(Part::Bool(actual)) if *actual==force) => {
            Ok(())
        }
        (true, "DeleteArtifacts", Change::DeleteArtifacts(ids)) => {
            selection(subject, "artifact_ids", ids, names::uuid)
        }
        (true, "DeleteArtifactTags", Change::DeleteArtifactTags(names)) => {
            selection(subject, "names", names, names::tag)
        }
        _ => Err(ContractError::Intent),
    }
}
