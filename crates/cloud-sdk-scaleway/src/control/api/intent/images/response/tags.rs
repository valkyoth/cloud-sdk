use super::*;

pub(super) fn check(subject: Subject<'_>, item: &Value, action: &str) -> Result<()> {
    let filter = subject.query("tags_filter").map(Part::text).transpose()?;
    let Some(value) = item.get("tags")? else {
        if matches!(action, "CreateArtifactTag" | "DeleteArtifactTags")
            || matches!(filter, Some("tagged_only" | "untagged_only"))
        {
            return Err(ContractError::Missing);
        }
        return Ok(());
    };
    let tags = value.array()?;
    if tags.len() > 256 {
        return Err(ContractError::Limit);
    }
    if matches!(
        (filter, tags.is_empty()),
        (Some("tagged_only"), true) | (Some("untagged_only"), false)
    ) {
        return Err(ContractError::Scope);
    }
    for (index, tag) in tags.iter().enumerate() {
        tag.with_text(names::tag)??;
        for previous in tags.iter().take(index) {
            if previous.with_text(|name| tag.with_text(|s| s == name))?? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    let contains = |part: &Part<'_>| tags.iter().any(|tag| echo(tag, part).is_ok());
    match action {
        "CreateArtifactTag" if !contains(subject.get("name").ok_or(ContractError::Missing)?) => {
            Err(ContractError::Scope)
        }
        "DeleteArtifactTags" => {
            let Some(Part::Array(names)) = subject.query("names") else {
                return Err(ContractError::Missing);
            };
            if names.iter().any(contains) {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
