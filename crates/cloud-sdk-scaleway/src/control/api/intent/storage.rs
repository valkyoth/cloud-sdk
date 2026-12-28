//! Block and File Storage operations. Never follow a returned object location.

use super::*;
use crate::identity::{BucketName, Region, ResourceId, Srn};
use crate::wire::json::Kind;

mod file;
mod requests;
mod responses;

pub(super) use requests::request;
pub(super) use responses::response;

/// Independent evidence for one storage operation. Byte counts are decimal GB multiples.
/// An attachment count of zero must be observed, not assumed.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum StorageChange<'a> {
    /// New device of this exact byte size.
    Empty(u64),
    /// Restore the specified snapshot with its observed size and optional growth.
    Restore {
        /// Exact source.
        snapshot: ResourceId<'a>,
        /// Size observed before this operation.
        original: u64,
        /// Optional explicit destination size.
        resize: Option<u64>,
    },
    /// Resize from a known current size.
    Resize(ResourceId<'a>, u64, u64),
    /// Non-size update to this resource.
    Update(ResourceId<'a>),
    /// Snapshot a reviewed parent resource, including its current contents.
    Snapshot(ResourceId<'a>),
    /// Delete only if no references or attachments were found in the preflight.
    Delete(ResourceId<'a>, u64),
    /// Read one independently verified regional Object Storage source.
    Import(Region, BucketName<'a>, &'a str),
    /// Export the specified snapshot to a reviewed destination, including overwrite risk.
    Export(ResourceId<'a>, Region, BucketName<'a>, &'a str),
}

/// Storage approval pinned to exactly one operation, project and locality.
/// The caller separately verifies current ownership, permissions, cost and state.
#[derive(Clone, Copy)]
pub struct StorageReview<'a> {
    operation: &'static str,
    project: ProjectId<'a>,
    locality: Locality,
    change: StorageChange<'a>,
    public: Option<bool>,
}

impl<'a> StorageReview<'a> {
    /// Bind one review to a versioned operation. No server state is inferred.
    pub fn new<O: Operation>(
        project: ProjectId<'a>,
        locality: Locality,
        change: StorageChange<'a>,
    ) -> Result<Self> {
        if !matches!(O::SPEC.service.as_str(), "block" | "file") || O::SPEC.method == Method::Get {
            return Err(ContractError::Route);
        }
        O::route(locality)?;
        Ok(Self {
            operation: O::ID,
            project,
            locality,
            change,
            public: None,
        })
    }

    /// Approve exactly this snapshot visibility setting, including any public grant.
    #[must_use]
    pub const fn visibility(mut self, public: bool) -> Self {
        self.public = Some(public);
        self
    }
}

impl<'a> Intent<'a> {
    /// Require this storage operation to match the separately reviewed evidence.
    pub const fn storage(mut self, review: &'a StorageReview<'a>) -> Self {
        self.approval = Approval::Storage(review);
        self
    }
}

/// Storage lifecycle observations. HTTP success alone does not establish availability.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum StorageState {
    /// The service explicitly reports availability.
    Available,
    /// Attached or otherwise in use.
    InUse,
    /// Ongoing transition; observe again only under the caller's polling budget.
    Pending,
    /// Explicit deletion, not a missing or unauthorized GET.
    Deleted,
    /// Explicit service error.
    Error,
    /// Locked, unrecognized or indeterminate. Do not infer completion.
    Indeterminate,
}

impl StorageState {
    /// Classify the exact status observed through the typed response view.
    #[must_use]
    pub fn classify(status: &str) -> Self {
        match status {
            "available" => Self::Available,
            "in_use" => Self::InUse,
            "creating" | "deleting" | "resizing" | "snapshotting" | "updating" | "exporting"
            | "cloning" => Self::Pending,
            "deleted" => Self::Deleted,
            "error" => Self::Error,
            _ => Self::Indeterminate,
        }
    }
}

const GB: u64 = 1_000_000_000;

fn action(spec: &Spec) -> Result<&'static str> {
    spec.key.rsplit('/').next().ok_or(ContractError::Route)
}

fn guard(condition: bool, error: ContractError) -> Result<()> {
    if condition { Ok(()) } else { Err(error) }
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn target<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

fn capacity(size: u64, max: u64) -> Result<()> {
    guard(
        (GB..=max).contains(&size) && size.is_multiple_of(GB),
        ContractError::Limit,
    )
}
