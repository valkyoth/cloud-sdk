//! Local discovery over generated operations, not a dynamic request builder.

use super::{
    Operation, generated,
    schema::{Collection, Paging, Spec},
};
use crate::identity::{ApiVersion, LocalityPolicy, ReleaseTrack};
use crate::workflow::Risk;
use cloud_sdk::{Method, ServiceId};
use core::fmt;

/// Query style and contract-specific maximum number of items per request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Pagination {
    /// Numbered pages with `page_size`.
    PageSize(u32),
    /// Numbered pages with `per_page`.
    PerPage(u32),
    /// Opaque continuation tokens with `page_size`.
    PageToken(u32),
    /// Numbered invoice export with a file rather than countable results.
    /// Select each page explicitly; `ControlClient::pages` rejects files.
    File(u32),
}

/// Credential-free facts from a sealed typed operation. A description never
/// grants authority to execute a request or access a returned resource.
#[derive(Clone, Copy)]
pub struct OperationInfo(&'static Spec);

impl OperationInfo {
    /// Inspect one typed contract without constructing a request.
    #[must_use]
    pub const fn of<O: Operation>() -> Self {
        Self(&O::SPEC)
    }

    /// Exact case-sensitive source identity, including version and interface.
    #[must_use]
    pub const fn id(self) -> &'static str {
        self.0.key
    }

    /// Service used in the control-plane credential binding.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        self.0.service
    }

    /// Wire version, not a Rust package version.
    #[must_use]
    pub const fn version(self) -> ApiVersion {
        self.0.version
    }

    /// Stable, beta or alpha lifecycle for this wire version.
    #[must_use]
    pub const fn track(self) -> ReleaseTrack {
        self.version().track()
    }

    /// Additional customer SDK coverage requiring explicit opt-in.
    /// This is independent of the wire version's lifecycle.
    #[must_use]
    pub const fn experimental(self) -> bool {
        self.0.experimental
    }

    /// Whether Scaleway marks the operation deprecated. This is separate
    /// from both alpha/beta versioning and the SDK's experimental opt-in.
    #[must_use]
    pub const fn deprecated(self) -> bool {
        self.0.deprecated
    }

    /// Locations admitted by the source, not a statement of tenant entitlement.
    #[must_use]
    pub const fn localities(self) -> LocalityPolicy<'static> {
        self.0.locations
    }

    /// Fixed HTTP method. Do not infer the cost or effect from it.
    #[must_use]
    pub const fn method(self) -> Method {
        self.0.method
    }

    /// Reviewed effect and cost class; always verify the current provider price.
    #[must_use]
    pub const fn risk(self) -> Risk {
        self.0.risk
    }

    /// Whether the shared policy requires prior remote state evidence.
    /// Product-specific checks can require additional evidence.
    #[must_use]
    pub const fn precondition(self) -> bool {
        self.0.precondition
    }

    /// Whether explicit acknowledgement of a sensitive read is mandatory.
    /// Absence of the flag never means the returned data is safe to log.
    #[must_use]
    pub const fn sensitive_read(self) -> bool {
        self.0.sensitive_read
    }

    /// Pagination profile, including file requests with explicit page selection.
    #[must_use]
    pub const fn pagination(self) -> Option<Pagination> {
        match self.0.pages {
            None => None,
            Some(p) if matches!(p.kind, Collection::File) => Some(Pagination::File(p.maximum)),
            Some(p) => Some(match p.style {
                Paging::PageSize => Pagination::PageSize(p.maximum),
                Paging::PerPage => Pagination::PerPage(p.maximum),
                Paging::PageToken => Pagination::PageToken(p.maximum),
            }),
        }
    }
}

impl fmt::Debug for OperationInfo {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_tuple("OperationInfo").field(&self.id()).finish()
    }
}

/// Iterate in source ID order without network or allocation. Includes
/// experimental customer contracts. Excludes disabled rows and data planes.
///
/// ```
/// use cloud_sdk_scaleway::control::{Operation, OperationInfo, find_operation, operations};
/// use cloud_sdk_scaleway::control::account::v3::project::ListProjects;
/// use cloud_sdk_scaleway::identity::Locality;
///
/// let list = OperationInfo::of::<ListProjects>();
/// assert!(list.localities().admits(Locality::Global));
/// assert_eq!(find_operation(ListProjects::ID).map(OperationInfo::id), Some(list.id()));
/// assert!(operations().any(|entry| entry.service() == list.service()));
/// ```
pub fn operations() -> impl DoubleEndedIterator<Item = OperationInfo> + Clone {
    generated::CATALOGUE.iter().copied().flatten().copied()
}

/// Find an exact source ID. Does not guess versions or accept aliases.
#[must_use]
pub fn find_operation(id: &str) -> Option<OperationInfo> {
    let chunks = generated::CATALOGUE;
    let i = chunks.partition_point(|part| part.last().is_some_and(|last| last.id() < id));
    let chunk = chunks.get(i)?;
    let index = chunk.binary_search_by_key(&id, |value| value.id()).ok()?;
    chunk.get(index).copied()
}
