use super::*;
use RegistryChange as Change;
use RegistryTarget as Target;

mod effect;

pub(super) fn check(
    subject: Subject<'_>,
    action: &str,
    artifact: bool,
    binding: &RegistryBinding<'_>,
    change: Change<'_>,
) -> Result<()> {
    let account = binding.account;
    if account == AccountScope::Unscoped {
        return Err(ContractError::Scope);
    }
    let inventory = matches!(
        (artifact, action),
        (false, "ListNamespaces" | "CreateNamespace") | (true, "ListRegistries")
    );
    let scoped_inventory = matches!(
        (artifact, action, binding.target),
        (false, "ListImages", Target::ImageInventory(_))
    );
    if !inventory && !scoped_inventory && account.project().is_none() {
        return Err(ContractError::Scope);
    }
    for field in subject.fields {
        let name = field.field.name;
        if name.ends_with("_id") && !name.ends_with("kms_key_id") {
            names::uuid(field.part.text()?)?;
        }
        if name == "description"
            && let Part::Text(value) = field.part
        {
            if value.len() > 4096 {
                return Err(ContractError::Limit);
            }
            if value.contains('\0') {
                return Err(ContractError::Value);
            }
        }
    }

    if let Some(name) = subject.get("name") {
        let name = name.text()?;
        match (artifact, action) {
            (false, "ListImages") => names::image(name)?,
            (false, "ListTags") | (true, "CreateArtifactTag") => names::tag(name)?,
            (false, _) => names::namespace(name)?,
            (true, _) => names::physical_name(name)?,
        }
    }

    if inventory {
        owner(subject)?;
    }
    if artifact {
        physical(subject, action, binding.target)?;
    } else {
        container(subject, action, binding.target)?;
    }
    effect::check(subject, action, artifact, change)
}

// Project-scoped callers must actually send the filter; an organization
// selector must never broaden a project selection to sibling projects.
fn owner(subject: Subject<'_>) -> Result<()> {
    match (subject.get("project_id"), subject.get("organization_id")) {
        (None, None) => Err(ContractError::Missing),
        (Some(_), Some(_)) => Err(ContractError::Combination),
        (None, Some(_)) if subject.account().project().is_some() => Err(ContractError::Scope),
        _ => Ok(()),
    }
}

fn selected(subject: Subject<'_>, field: &str, expected: ResourceId<'_>) -> Result<()> {
    let value = subject.get(field).ok_or(ContractError::Missing)?.text()?;
    if value != expected.as_str() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn distinct(ids: &[ResourceId<'_>]) -> Result<()> {
    for (i, id) in ids.iter().enumerate() {
        if ids.iter().take(i).any(|p| p == id) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn container(subject: Subject<'_>, action: &str, target: Target<'_>) -> Result<()> {
    match (action, target) {
        ("ListNamespaces" | "CreateNamespace", Target::Containers) => Ok(()),
        (
            "GetNamespace" | "UpdateNamespace" | "DeleteNamespace" | "ListImages",
            Target::Namespace(namespace),
        ) => selected(subject, "namespace_id", namespace),
        ("ListImages", Target::ImageInventory(namespaces)) => {
            if subject.query("namespace_id").is_some() {
                return Err(ContractError::Scope);
            }
            owner(subject)?;
            if namespaces.is_empty() {
                return Err(ContractError::Missing);
            }
            if namespaces.len() > 100 {
                return Err(ContractError::Limit);
            }
            distinct(namespaces)
        }
        (
            "GetImage" | "UpdateImage" | "DeleteImage" | "ListTags",
            Target::Image { namespace, image },
        ) => {
            distinct(&[namespace, image])?;
            selected(subject, "image_id", image)
        }
        (
            "GetTag" | "DeleteTag",
            Target::Tag {
                namespace,
                image,
                tag,
            },
        ) => {
            distinct(&[namespace, image, tag])?;
            selected(subject, "tag_id", tag)
        }
        _ => Err(ContractError::Scope),
    }
}

fn physical(subject: Subject<'_>, action: &str, target: Target<'_>) -> Result<()> {
    match (action, target) {
        ("ListRegistries" | "CreateRegistry", Target::PhysicalRegistries) => Ok(()),
        (
            "GetRegistry" | "UpdateRegistry" | "DeleteRegistry" | "ListNamespaces"
            | "CreateNamespace",
            Target::PhysicalRegistry(id),
        ) => selected(subject, "registry_id", id),
        (
            "GetNamespace" | "UpdateNamespace" | "DeleteNamespace" | "ListRepositories",
            Target::ArtifactNamespace {
                registry,
                namespace,
            },
        ) => {
            distinct(&[registry, namespace])?;
            selected(subject, "namespace_id", namespace)
        }
        (
            "GetRepository" | "DeleteRepository" | "ListArtifacts" | "DeleteArtifacts",
            Target::Repository {
                registry,
                namespace,
                repository,
            },
        ) => {
            distinct(&[registry, namespace, repository])?;
            if action == "DeleteArtifacts" {
                let Some(Part::Array(ids)) = subject.query("artifact_ids") else {
                    return Err(ContractError::Missing);
                };
                for id in ids {
                    let value = id.text()?;
                    if [registry, namespace, repository]
                        .iter()
                        .any(|id| id.as_str() == value)
                    {
                        return Err(ContractError::Scope);
                    }
                }
                Ok(())
            } else {
                selected(subject, "repository_id", repository)
            }
        }
        (
            "GetArtifact" | "CreateArtifactTag" | "DeleteArtifactTags",
            Target::Artifact {
                registry,
                namespace,
                repository,
                artifact,
            },
        ) => {
            distinct(&[registry, namespace, repository, artifact])?;
            selected(subject, "artifact_id", artifact)
        }
        _ => Err(ContractError::Scope),
    }
}
