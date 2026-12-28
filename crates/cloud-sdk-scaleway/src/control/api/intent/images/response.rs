use super::*;
use crate::identity::Srn;
use crate::wire::json::Kind;
use RegistryTarget as Target;

mod tags;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Resource {
    Registry,
    Namespace,
    Image,
    Tag,
    Repository,
    Artifact,
}

impl Resource {
    fn of(action: &str) -> Result<Self> {
        match action {
            "ListRegistries" | "GetRegistry" | "CreateRegistry" | "UpdateRegistry"
            | "DeleteRegistry" => Ok(Self::Registry),
            "ListNamespaces" | "GetNamespace" | "CreateNamespace" | "UpdateNamespace"
            | "DeleteNamespace" => Ok(Self::Namespace),
            "ListImages" | "GetImage" | "UpdateImage" | "DeleteImage" => Ok(Self::Image),
            "ListTags" | "GetTag" | "DeleteTag" => Ok(Self::Tag),
            "ListRepositories" | "GetRepository" | "DeleteRepository" => Ok(Self::Repository),
            "ListArtifacts" | "GetArtifact" | "CreateArtifactTag" | "DeleteArtifactTags" => {
                Ok(Self::Artifact)
            }
            _ => Err(ContractError::Route),
        }
    }

    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::Registry => ("registry_id", "registries"),
            Self::Namespace => ("namespace_id", "namespaces"),
            Self::Repository => ("repository_id", "repositories"),
            Self::Artifact => ("artifact_id", "artifacts"),
            Self::Image => ("image_id", "images"),
            Self::Tag => ("tag_id", "tags"),
        }
    }
}

pub(super) fn check(
    subject: Subject<'_>,
    spec: &Spec,
    action: &str,
    artifact: bool,
    binding: &RegistryBinding<'_>,
    data: &Value,
) -> Result<()> {
    let resource = Resource::of(action)?;
    let items = if let Some(profile) = spec.pages {
        let items = data.required(profile.name)?.array()?;
        if items.len() > 100 {
            return Err(ContractError::Limit);
        }
        items
    } else {
        core::slice::from_ref(data)
    };
    for (index, item) in items.iter().enumerate() {
        check_account(binding.account, item)?;
        equal(item.required("region")?, binding.region.as_str())?;
        let id = item.required("id")?;
        id.with_text(names::uuid)??;
        if let Some(selected) = subject.path(resource.fields().0) {
            echo(id, selected)?;
        }
        if let Some(srn) = item.get("srn")? {
            srn.with_text(|s| {
                let parsed = Srn::parse(s).map_err(|_| ContractError::Value)?;
                parsed
                    .verify_scope(
                        spec.service,
                        subject.destination.locality(),
                        None,
                        resource.fields().1,
                    )
                    .map_err(|_| ContractError::Scope)?;
                equal(id, parsed.resource_id())
            })??;
        }
        parents(item, id, resource, binding.target)?;
        metadata(subject, item, resource, artifact, binding)?;
        for earlier in items.iter().take(index) {
            unique(item, earlier, resource)?;
        }
        if matches!(resource, Resource::Image | Resource::Artifact) {
            tags::check(subject, item, action)?;
        }
    }
    Ok(())
}

// UUIDs are unique within each page. Apply the documented name constraints
// only in their actual scope: an image name can recur in another namespace.
fn unique(item: &Value, earlier: &Value, resource: Resource) -> Result<()> {
    let same = |field: &str| -> Result<bool> {
        let current = item.required(field)?;
        let seen = earlier.required(field)?;
        Ok(current.with_text(|a| seen.with_text(|b| a == b))??)
    };
    let names_in_scope = match resource {
        Resource::Registry => same("project_id")?,
        Resource::Image => same("namespace_id")?,
        Resource::Namespace | Resource::Tag => true,
        Resource::Repository | Resource::Artifact => false,
    };
    if same("id")? || (names_in_scope && same("name")?) {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}

fn ancestor(
    item: &Value,
    id: &Value,
    key: &str,
    parent: ResourceId<'_>,
    required: bool,
) -> Result<()> {
    if id.with_text(|id| id == parent.as_str())? {
        return Err(ContractError::Scope);
    }
    match item.get(key)? {
        Some(value) => equal(value, parent.as_str()),
        None if required => Err(ContractError::Missing),
        None => Ok(()),
    }
}

// The wire usually supplies only the immediate parent. Check any extra
// ancestry it does supply, without substituting it for the caller's evidence.
fn parents(item: &Value, id: &Value, resource: Resource, target: Target<'_>) -> Result<()> {
    let check = |key, parent, required| ancestor(item, id, key, parent, required);
    match (resource, target) {
        (Resource::Namespace, Target::Containers)
        | (Resource::Namespace, Target::Namespace(_))
        | (Resource::Registry, Target::PhysicalRegistries | Target::PhysicalRegistry(_)) => Ok(()),
        (Resource::Image, Target::Namespace(namespace) | Target::Image { namespace, .. }) => {
            check("namespace_id", namespace, true)
        }
        (Resource::Image, Target::ImageInventory(namespaces)) => {
            let namespace = item.required("namespace_id")?;
            if !namespace.with_text(|s| namespaces.iter().any(|id| id.as_str() == s))?
                || id.with_text(|s| namespaces.iter().any(|id| id.as_str() == s))?
            {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        (
            Resource::Tag,
            Target::Image { namespace, image }
            | Target::Tag {
                namespace, image, ..
            },
        ) => {
            check("namespace_id", namespace, false)?;
            check("image_id", image, true)
        }
        (
            Resource::Namespace,
            Target::PhysicalRegistry(registry) | Target::ArtifactNamespace { registry, .. },
        ) => check("registry_id", registry, true),
        (
            Resource::Repository,
            Target::ArtifactNamespace {
                registry,
                namespace,
            }
            | Target::Repository {
                registry,
                namespace,
                ..
            },
        ) => {
            check("registry_id", registry, false)?;
            check("namespace_id", namespace, true)
        }
        (
            Resource::Artifact,
            Target::Repository {
                registry,
                namespace,
                repository,
            }
            | Target::Artifact {
                registry,
                namespace,
                repository,
                ..
            },
        ) => {
            check("registry_id", registry, false)?;
            check("namespace_id", namespace, false)?;
            check("repository_id", repository, true)
        }
        _ => Err(ContractError::Scope),
    }
}

fn metadata(
    subject: Subject<'_>,
    item: &Value,
    resource: Resource,
    artifact: bool,
    binding: &RegistryBinding<'_>,
) -> Result<()> {
    let name = item.required("name")?;
    name.with_text(|s| match (artifact, resource) {
        (_, Resource::Image) => names::image(s),
        (_, Resource::Tag) => names::tag(s),
        (_, Resource::Artifact) => names::artifact_path(s),
        (false, Resource::Namespace) => names::namespace(s),
        _ => names::physical_name(s),
    })??;
    if let Some(filter) = subject.get("name")
        && resource != Resource::Artifact
    {
        if artifact && subject.query("name").is_some() {
            let partial = filter.text()?;
            if !name.with_text(|s| s.contains(partial))? {
                return Err(ContractError::Scope);
            }
        } else {
            echo(name, filter)?;
        }
    }
    if matches!(
        (artifact, resource),
        (false, Resource::Namespace) | (true, Resource::Registry)
    ) {
        let project = item.required("project_id")?;
        project.with_text(names::uuid)??;
        item.required("organization_id")?.with_text(names::uuid)??;
        if !artifact {
            if let Some(endpoint) = item.get("endpoint")? {
                names::endpoint(endpoint, project, binding.region, name)?;
            }
            visibility(subject, item)?;
        } else if let Some(host) = item.get("hostname")? {
            host.with_text(names::hostname)??;
        }
    }
    if resource == Resource::Image
        && let Some(requested) = subject.get("visibility")
    {
        echo(item.required("visibility")?, requested)?;
    }
    if matches!(resource, Resource::Tag | Resource::Artifact)
        && let Some(digest) = item.get("digest")?
    {
        digest.with_text(names::digest)??;
    }
    if artifact && matches!(resource, Resource::Namespace | Resource::Registry) {
        let key = if resource == Resource::Registry {
            "default_kms_key_id"
        } else {
            "kms_key_id"
        };
        if let Some(requested) = subject.get(key) {
            echo(item.required(key)?, requested)?;
        }
        if let Some(value) = item.get(key)?
            && value.kind() != Kind::Null
        {
            value.with_text(names::key)??;
        }
    }
    Ok(())
}

fn visibility(subject: Subject<'_>, item: &Value) -> Result<()> {
    let expected = match subject.get("is_public") {
        Some(Part::Bool(value)) => *value,
        None if input::find(subject.fields, Location::Body, "name").is_some() => false,
        _ => return Ok(()),
    };
    if item.required("is_public")?.boolean()? != expected {
        return Err(ContractError::Scope);
    }
    Ok(())
}
