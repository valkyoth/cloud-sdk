//! Secret Manager and Key Manager. A review is not an execution permit.
//!
//! Treat metadata, including names and tags, as sensitive. Never put payloads
//! there. Refresh observations and verify project ownership independently.
use super::*;
use crate::{
    control::{key_manager::v1alpha1::api as k, secret_manager::v1beta1::api as m},
    identity::{Region, ResourceId, Srn},
    wire::{
        json::Kind as Json,
        scalar::{Duration, Timestamp},
    },
};
use cloud_sdk_sanitization::SecretBuffer;

mod check;
pub mod key;
mod protected;
pub mod remote;
pub mod secret;
use check::*;

/// Independently reviewed effect. Only one product decision is active.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Action<'a> {
    /// Provision a key with these exact properties.
    CreateKey(key::Creation),
    /// Change a specific observed key or request its public/import parameters.
    Key(key::Snapshot<'a>, key::Change<'a>),
    /// Provision a secret with these exact properties.
    CreateSecret(secret::Creation<'a>),
    /// Change a specific independently observed secret.
    Secret(secret::Snapshot<'a>, secret::Change),
    /// Inspect a revision or a reviewed alias and its expected resolution.
    InspectVersion(ResourceId<'a>, secret::Selector),
    /// Change an exact revision, never an alias.
    Version(secret::Snapshot<'a>, secret::Version, secret::VersionChange),
    /// One metered remote operation, bound to the exact guarded operands.
    Remote(key::Snapshot<'a>, remote::Call<'a>),
    /// Publish one immutable value and explicitly decide the fate of the prior version.
    Publish(secret::Snapshot<'a>, secret::Publish<'a>),
    /// Read one exact revision. Even a GET may disable or delete the version.
    Access(secret::Snapshot<'a>, secret::Access),
}

/// A project- and region-specific observation. Supplying this evidence does
/// not authorize automatic retries, reveal payloads or prove current state.
#[derive(Clone, Copy, Default)]
pub struct Review<'a> {
    binding: Option<(ProjectId<'a>, Region, Timestamp, &'a Action<'a>)>,
}

impl<'a> Intent<'a> {
    /// Replace the previous product decision. Supply current trusted UTC time,
    /// independently checked ownership and fresh lifecycle evidence. Review
    /// the complete request again at the permit boundary.
    pub const fn vault(
        mut self,
        project: ProjectId<'a>,
        region: Region,
        now: Timestamp,
        action: &'a Action<'a>,
    ) -> Self {
        self.approval = Approval::Vault(Review {
            binding: Some((project, region, now, action)),
        });
        self
    }
}

fn reviewed<'a>(s: Subject<'a>) -> Result<(Timestamp, Action<'a>)> {
    let Approval::Vault(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let (project, region, now, action) = review.binding.ok_or(ContractError::Intent)?;
    scope(s.account().project() == Some(project) && locality(s)? == region)?;
    Ok((now, *action))
}

/// Restore only within a provider-confirmed window. A delete must always be
/// treated as permanent; neither an empty success nor a local timer proves recovery.
#[derive(Clone, Copy)]
pub struct Recovery {
    /// Observed deletion request time.
    pub requested: Timestamp,
    /// Independently checked exclusive end of the recovery window.
    pub before: Timestamp,
}

impl Recovery {
    fn check(self, now: Timestamp) -> Result<()> {
        confirm(self.requested <= now && now < self.before)
    }
}

enum Product {
    Key,
    Secret,
    Remote,
    Value,
}

fn route(spec: &Spec) -> Result<(Product, &'static str)> {
    let (service, prefix) = match (spec.owner, spec.service.as_str(), spec.version) {
        (68, "key-manager", ApiVersion::V1Alpha1) => (Product::Key, "key_manager/v1alpha1/Api/"),
        (68, "secret-manager", ApiVersion::V1Beta1) => {
            (Product::Secret, "secret_manager/v1beta1/Api/")
        }
        (69, "key-manager", ApiVersion::V1Alpha1)
            if spec.risk == Risk::BillableMutation && spec.sensitive_read && spec.precondition =>
        {
            (Product::Remote, "key_manager/v1alpha1/Api/")
        }
        (69, "secret-manager", ApiVersion::V1Beta1)
            if spec.risk == Risk::BillableDestructive
                && spec.sensitive_read
                && spec.precondition =>
        {
            (Product::Value, "secret_manager/v1beta1/Api/")
        }
        _ => return Err(ContractError::Route),
    };
    Ok((
        service,
        spec.key.strip_prefix(prefix).ok_or(ContractError::Route)?,
    ))
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, _: Intent<'_>) -> Result<()> {
    let (product, op) = route(spec)?;
    locality(s)?;
    if op == "ListAlgorithms" {
        scope(s.account() == AccountScope::Unscoped)?;
    } else if matches!(op, "ListKeys" | "ListSecrets") {
        if s.account().project().is_some() {
            required(s, "project_id")?;
        } else {
            required(s, "organization_id")?;
        }
    } else {
        scope(s.account().project().is_some())?;
    }
    // Never silently accept explicit null as omission or as authority to clear
    // a retention policy. Empty tag arrays remain deliberate replacements.
    for field in s.fields {
        valid(!matches!(field.part, Part::Null))?;
    }
    metadata(s)?;
    match product {
        Product::Key => key::request(s, op),
        Product::Secret => secret::request(s, op),
        Product::Remote => remote::request(s, op),
        Product::Value => secret::value::request(s, op),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (product, op) = route(spec)?;
    match product {
        Product::Key => key::response(s, op, data),
        Product::Secret => secret::response(s, op, data),
        Product::Remote => remote::response(s, op, data),
        Product::Value => secret::value::response(s, op, data),
    }
}
