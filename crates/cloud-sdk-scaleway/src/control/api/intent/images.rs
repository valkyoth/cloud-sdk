//! Review evidence for Container Registry v1 and the restricted, experimental
//! Artifact Registry v1alpha1 control API. Not distribution credentials or URLs.
//!
//! Use `Intent::registry` with an independently reviewed binding. Identity
//! that is not present on the wire (for example an artifact's registry) must
//! be established by the caller through prior trusted observations. These
//! declarations do not grant remote permissions or replace C13 confirmation.
//!
//! Build a scoped Container Registry image read without sending anything:
//!
//! ```
//! use cloud_sdk_scaleway::control::{Intent, registry::v1::api::GetImage,
//!     images::{RegistryBinding, RegistryReview, RegistryTarget}};
//! use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId};
//!
//! let image = ResourceId::new("44444444-4444-4444-8444-444444444444")?;
//! let scope = RegistryBinding {
//!     account: AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?),
//!     region: Region::FrPar,
//!     target: RegistryTarget::Image {
//!         namespace: ResourceId::new("33333333-3333-4333-8333-333333333333")?,
//!         image,
//!     },
//! };
//! let request = GetImage::request(image.as_str())?;
//! let intent = Intent::default().registry(RegistryReview::container(&scope));
//! # let _ = (request, intent);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```
//!
//! For an enrolled customer, select one physical registry in Milan:
//!
//! ```
//! use cloud_sdk_scaleway::control::{Intent, artifactregistry::v1alpha1::api::ListNamespaces,
//!     images::{RegistryBinding, RegistryReview, RegistryTarget}};
//! use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId};
//!
//! let registry = ResourceId::new("66666666-6666-4666-8666-666666666666")?;
//! let scope = RegistryBinding {
//!     account: AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?),
//!     region: Region::ItMil,
//!     target: RegistryTarget::PhysicalRegistry(registry),
//! };
//! let request = ListNamespaces::request(registry.as_str())?
//!     .with(ListNamespaces::PAGE_SIZE, 20)?;
//! let intent = Intent::default().experimental()
//!     .registry(RegistryReview::eligible_artifacts(&scope));
//! # let _ = (request, intent);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```

use super::*;
use crate::identity::{Region, ResourceId};

mod names;
mod request;
mod response;

/// Independent resource selection. Keep the entire parent chain together.
/// These UUIDs are observations, not values extracted from an untrusted URL.
#[derive(Clone, Copy)]
pub enum RegistryTarget<'a> {
    /// List or provision Container Registry namespaces for the selected account.
    Containers,
    /// List images across a reviewed set of Container Registry namespaces.
    /// Use `Namespace` instead when sending a single namespace filter.
    ImageInventory(&'a [ResourceId<'a>]),
    /// One Container Registry namespace or its image collection.
    Namespace(ResourceId<'a>),
    /// A container image or its tags.
    Image {
        /// Owning namespace.
        namespace: ResourceId<'a>,
        /// Image in that namespace.
        image: ResourceId<'a>,
    },
    /// A specific container tag. Forced removal requires additional review.
    Tag {
        /// Owning namespace.
        namespace: ResourceId<'a>,
        /// Parent image.
        image: ResourceId<'a>,
        /// Tag resource ID, not its name or digest.
        tag: ResourceId<'a>,
    },
    /// List or provision physical Artifact Registries.
    PhysicalRegistries,
    /// One physical registry or its namespaces.
    PhysicalRegistry(ResourceId<'a>),
    /// One Artifact Registry namespace or its repositories.
    ArtifactNamespace {
        /// Owning physical registry.
        registry: ResourceId<'a>,
        /// Exact namespace.
        namespace: ResourceId<'a>,
    },
    /// One repository or its artifacts.
    Repository {
        /// Owning physical registry.
        registry: ResourceId<'a>,
        /// Parent namespace.
        namespace: ResourceId<'a>,
        /// Exact repository.
        repository: ResourceId<'a>,
    },
    /// One artifact or its name-based tags.
    Artifact {
        /// Owning physical registry.
        registry: ResourceId<'a>,
        /// Parent namespace.
        namespace: ResourceId<'a>,
        /// Parent repository.
        repository: ResourceId<'a>,
        /// Artifact UUID, not a repository path or content digest.
        artifact: ResourceId<'a>,
    },
}

/// A selection reviewed independently of request fields and response data.
#[derive(Clone, Copy)]
pub struct RegistryBinding<'a> {
    /// The exact credential account scope, including the project when selected.
    pub account: AccountScope<'a>,
    /// Expected physical region. Artifact Registry only supports Milan.
    pub region: Region,
    /// Reviewed product and resource hierarchy.
    pub target: RegistryTarget<'a>,
}

/// Caller-reviewed capacity for one additional object. This is a local
/// ceiling, not a server quota lookup or reservation.
#[derive(Clone, Copy)]
pub struct RegistryQuota {
    /// Independently observed current count.
    pub used: u64,
    /// Caller-selected maximum count for this resource type and scope.
    pub maximum: u64,
}

/// Exact visibility to publish, including inheritance from a parent namespace.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum RegistryVisibility {
    /// No anonymous pulls.
    Private,
    /// Allow anonymous pulls.
    Public,
    /// Apply namespace visibility to an image, possibly exposing it.
    Inherit,
    /// Explicit nullable namespace update. Does not assert any resulting visibility.
    Reset,
}

/// One reviewed operation class. All changes still require independent
/// approval, a satisfied remote-state check and the original wire plan.
#[derive(Clone, Copy, Default)]
pub enum RegistryChange<'a> {
    /// Only read the selected metadata.
    #[default]
    Observe,
    /// Create a container namespace.
    CreateNamespace {
        /// Exact reviewed name.
        name: &'a str,
        /// Allow public access. Omission on the wire never permits public access.
        public: bool,
        /// A free namespace slot and no existing namespace in the region.
        quota: RegistryQuota,
    },
    /// Create a physical registry or one of its namespaces, as selected by the binding.
    Provision {
        /// Exact reviewed name.
        name: &'a str,
        /// None requires omission. An empty string explicitly reviews that wire value.
        key: Option<&'a str>,
        /// One free slot in the parent is required.
        quota: RegistryQuota,
    },
    /// Create an artifact tag, not a Container Registry tag.
    CreateTag {
        /// Exact reviewed tag.
        name: &'a str,
        /// One free tag slot is required.
        quota: RegistryQuota,
    },
    /// Edit only descriptive metadata.
    Description,
    /// Change a namespace or image's visibility.
    Visibility(RegistryVisibility),
    /// Write a reviewed KMS key UUID (or explicitly send the empty string).
    /// Verify the key's ownership, region, state and permissions independently.
    SetKey(&'a str),
    /// Delete the selected namespace, image, physical registry or repository.
    /// Includes all independently reviewed effects on its contents.
    DeleteTree,
    /// Delete the exact container tag. A forced delete may affect other tags
    /// sharing the digest; verify the complete impact before acknowledging it.
    DeleteTag {
        /// Must exactly match the required `force` query field.
        force: bool,
    },
    /// Delete exactly these names in order from the selected artifact.
    DeleteArtifactTags(&'a [&'a str]),
    /// Delete exactly these artifact UUIDs in order. The caller must first
    /// verify all belong to the independently bound repository.
    DeleteArtifacts(&'a [&'a str]),
}

/// Compact borrowed evidence. Default values never authorize registry access.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct RegistryReview<'a> {
    binding: Option<&'a RegistryBinding<'a>>,
    eligible: bool,
    change: RegistryChange<'a>,
}

impl<'a> RegistryReview<'a> {
    /// Review a Container Registry selection. Not valid for Artifact Registry.
    pub const fn container(binding: &'a RegistryBinding<'a>) -> Self {
        Self {
            binding: Some(binding),
            eligible: false,
            change: RegistryChange::Observe,
        }
    }
    /// Confirm customer eligibility for the restricted Artifact Registry.
    /// `Intent::experimental` is also mandatory and is not proof of enrollment.
    pub const fn eligible_artifacts(binding: &'a RegistryBinding<'a>) -> Self {
        Self {
            binding: Some(binding),
            eligible: true,
            change: RegistryChange::Observe,
        }
    }
    /// Replace observation-only intent with one explicit action.
    pub const fn change(mut self, change: RegistryChange<'a>) -> Self {
        self.change = change;
        self
    }
}

impl<'a> Intent<'a> {
    /// Bind independent registry evidence. Other products' approvals are not reused.
    pub const fn registry(mut self, review: RegistryReview<'a>) -> Self {
        self.approval = Approval::Images(review);
        self
    }
}

fn action(spec: &Spec) -> Result<&str> {
    spec.key.rsplit('/').next().ok_or(ContractError::Route)
}

fn product(spec: &Spec) -> Result<bool> {
    match (spec.service.as_str(), spec.version) {
        ("registry", ApiVersion::V1) => Ok(false),
        ("artifact-registry", ApiVersion::V1Alpha1) => Ok(true),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn request(subject: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let artifact = product(spec)?;
    let Approval::Images(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    let binding = review.binding.ok_or(ContractError::Intent)?;
    if review.eligible != artifact || (artifact && !intent.experimental) {
        return Err(ContractError::Intent);
    }
    if artifact && binding.region != Region::ItMil {
        return Err(ContractError::Route);
    }
    if Locality::Regional(binding.region) != subject.destination.locality()
        || binding.account != subject.account()
    {
        return Err(ContractError::Scope);
    }
    request::check(subject, action(spec)?, artifact, binding, review.change)
}

pub(super) fn response(subject: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let artifact = product(spec)?;
    let Approval::Images(review) = subject.intent.approval else {
        return Err(ContractError::Intent);
    };
    let binding = review.binding.ok_or(ContractError::Intent)?;
    response::check(subject, spec, action(spec)?, artifact, binding, data)
}
