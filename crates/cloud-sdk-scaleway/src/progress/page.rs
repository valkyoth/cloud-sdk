use cloud_sdk::pagination::{
    PaginationBudget, PaginationError, PaginationLimits, PaginationProgress, SnapshotId,
    SnapshotPolicy,
};
use cloud_sdk::transport::ResponseHeaders;

use super::{PageScope, ProgressError, metadata::decimal};

/// A nonzero traversal size admitted by the operation's source-defined profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageSize(u32);

impl PageSize {
    /// Validates the common 1..=100 range.
    pub const fn standard(value: u32) -> Result<Self, ProgressError> {
        Self::bounded(value, 100)
    }

    /// Validates an explicit operation cap up to 1000. Select larger caps
    /// only for operations which actually support them.
    pub const fn bounded(value: u32, maximum: u32) -> Result<Self, ProgressError> {
        if value == 0 || value > maximum || maximum > 1000 {
            return Err(ProgressError::PageRange);
        }
        Ok(Self(value))
    }

    /// Returns the fixed request size.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Selects the operation's authoritative total. Two supplied totals must agree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TotalSource {
    /// Require the decoded `total_count`.
    Body,
    /// Require the retained `X-Total-Count`.
    Header,
    /// Require at least one of the two sources.
    Either,
    /// Accept a total from either source if present. Presence and value
    /// must remain stable. Only select where no-total termination is valid.
    Optional,
    /// No total is defined. Numbered pages stop on a short page; cursors
    /// stop only when the protocol explicitly indicates the end.
    Absent,
}

/// Hard limits on accepted pages, items, state bytes and aggregate body bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageLimits {
    pub(super) pages: PaginationLimits,
    bytes: u64,
    snapshot: SnapshotPolicy,
}

impl PageLimits {
    #[cfg(feature = "control")]
    pub(crate) const fn max_cursor_bytes(self) -> usize {
        self.pages.max_state_bytes()
    }

    /// Selects nonzero traversal bounds, not a per-response transport allowance.
    pub const fn new(pages: PaginationLimits, max_body_bytes: u64) -> Result<Self, ProgressError> {
        if max_body_bytes == 0 {
            return Err(ProgressError::ByteBudget);
        }
        Ok(Self {
            pages,
            bytes: max_body_bytes,
            snapshot: SnapshotPolicy::Optional,
        })
    }

    /// Overrides stable optional snapshot presence for protocols that require
    /// a snapshot on every page, or forbid snapshots altogether.
    #[must_use]
    pub const fn with_snapshot_policy(mut self, policy: SnapshotPolicy) -> Self {
        self.snapshot = policy;
        self
    }

    pub(super) const fn budget(self) -> PaginationBudget {
        PaginationBudget::new(self.pages, self.snapshot)
    }
}

/// One checked response's actual entry count, body size and total evidence.
#[derive(Debug)]
pub struct PageObservation<'a> {
    scope: PageScope<'a>,
    pub(super) entries: usize,
    bytes: u64,
    body_total: Option<u64>,
    header_total: Option<u64>,
    pub(super) snapshot: Option<SnapshotId<'a>>,
}

impl<'a> PageObservation<'a> {
    /// Retain these names for total and forbidden continuation checks.
    /// Treat the link and location values as sensitive, even on rejection.
    pub const HEADER_NAMES: &'static [&'static str] = &["x-total-count", "link", "location"];

    /// Reads the retained header once. Duplicates are already forbidden by
    /// `ResponseHeaders`. These profiles never accept HTTP continuation links.
    pub fn new(
        scope: PageScope<'a>,
        entries: usize,
        body_bytes: u64,
        total_count: Option<u64>,
        headers: &ResponseHeaders<'_>,
    ) -> Result<Self, ProgressError> {
        if headers.get("link").is_some() || headers.get("location").is_some() {
            return Err(ProgressError::UnexpectedLink);
        }
        if entries != 0 && body_bytes == 0 {
            return Err(ProgressError::ByteBudget);
        }
        let header_total = headers
            .get("x-total-count")
            .map(|h| decimal(h.value()))
            .transpose()?;
        Self::from_checked(scope, entries, body_bytes, total_count, header_total)
    }

    pub(crate) fn from_checked(
        scope: PageScope<'a>,
        entries: usize,
        body_bytes: u64,
        total_count: Option<u64>,
        header_total: Option<u64>,
    ) -> Result<Self, ProgressError> {
        if let (Some(body), Some(header)) = (total_count, header_total)
            && body != header
        {
            return Err(ProgressError::UnexpectedTotal);
        }
        Ok(Self {
            scope,
            entries,
            bytes: body_bytes,
            body_total: total_count,
            header_total,
            snapshot: None,
        })
    }

    /// Binds an exact snapshot identity. Presence and value must be stable
    /// from the first accepted page.
    #[must_use]
    pub const fn with_snapshot(mut self, snapshot: SnapshotId<'a>) -> Self {
        self.snapshot = Some(snapshot);
        self
    }

    pub(super) fn total(&self, traversal: &Traversal<'_>) -> Result<Option<u64>, ProgressError> {
        if self.scope != traversal.scope {
            return Err(ProgressError::ScopeMismatch);
        }
        let either = self.body_total.or(self.header_total);
        let count = match traversal.source {
            TotalSource::Body => self.body_total,
            TotalSource::Header => self.header_total,
            TotalSource::Either => either,
            TotalSource::Optional => return Ok(either),
            TotalSource::Absent if either.is_none() => return Ok(None),
            TotalSource::Absent => return Err(ProgressError::UnexpectedTotal),
        };
        count.map(Some).ok_or(ProgressError::MissingTotal)
    }
}

/// Exact accepted progress. A rejected page never contributes to any counter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PageProgress {
    /// Accepted responses, including an empty terminal page.
    pub pages: u32,
    /// Accepted entries across those responses.
    pub items: u64,
    /// Sum of their body byte lengths.
    pub body_bytes: u64,
    /// Stable reported total, when the protocol has one.
    pub total: Option<u64>,
    /// True only after a validated final response, never solely on cancellation.
    pub complete: bool,
}

pub(super) struct Traversal<'a> {
    pub scope: PageScope<'a>,
    pub limits: PageLimits,
    pub size: PageSize,
    pub source: TotalSource,
    pub progress: PageProgress,
}

impl Traversal<'_> {
    pub fn remaining_bytes(&self) -> u64 {
        self.limits.bytes.saturating_sub(self.progress.body_bytes)
    }

    pub fn check(&self, page: &PageObservation<'_>, more: bool) -> Result<u64, ProgressError> {
        let next = self
            .progress
            .body_bytes
            .checked_add(page.bytes)
            .ok_or(ProgressError::ByteBudget)?;
        if next > self.limits.bytes || more && next == self.limits.bytes {
            return Err(ProgressError::ByteBudget);
        }
        let added = u64::try_from(page.entries).map_err(|_| PaginationError::InvalidEntryCount)?;
        let items = self
            .progress
            .items
            .checked_add(added)
            .ok_or(PaginationError::ItemBudgetExceeded)?;
        if more && items >= self.limits.pages.max_items() {
            return Err(PaginationError::ItemBudgetExceeded.into());
        }
        Ok(next)
    }

    pub fn commit(
        &mut self,
        accepted: PaginationProgress,
        body_bytes: u64,
        total: Option<u64>,
        complete: bool,
    ) -> PageProgress {
        self.progress = PageProgress {
            pages: accepted.requests(),
            items: accepted.items(),
            body_bytes,
            total,
            complete,
        };
        self.progress
    }
}
