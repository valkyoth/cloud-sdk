use cloud_sdk::pagination::{
    NumberedPageMetadata, NumberedPageObservation, NumberedPagination, PageNumber, PagerControl,
    PagerDriver, PagerStep, PaginationError,
};

use super::page::Traversal;
use super::{
    PageLimits, PageObservation, PageProgress, PageScope, PageSize, ProgressError, TotalSource,
};

/// Name of the fixed size parameter sent alongside the one-based `page`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizeParameter {
    /// Standard `page_size`.
    PageSize,
    /// Instance v1 `per_page`, always at most 100.
    PerPage,
}

impl SizeParameter {
    /// Returns the wire spelling, without query delimiters.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PageSize => "page_size",
            Self::PerPage => "per_page",
        }
    }
}

/// Single-owner numbered traversal with a fixed page size and total source.
pub struct NumberedPager<'a> {
    traversal: Traversal<'a>,
    parameter: SizeParameter,
    max_page: u32,
    driver: PagerDriver<NumberedPagination>,
}

impl<'a> NumberedPager<'a> {
    /// Starts at page one. The operation mapping selects all wire policies.
    pub fn new(
        scope: PageScope<'a>,
        parameter: SizeParameter,
        size: PageSize,
        source: TotalSource,
        limits: PageLimits,
    ) -> Result<Self, ProgressError> {
        Self::starting_at(scope, parameter, size, source, limits, PageNumber::new(1)?)
    }

    /// Starts at an explicit positive signed-32-bit page. Progress counts
    /// only pages fetched by this traversal; totals describe the full list.
    pub fn starting_at(
        scope: PageScope<'a>,
        parameter: SizeParameter,
        size: PageSize,
        source: TotalSource,
        limits: PageLimits,
        first: PageNumber,
    ) -> Result<Self, ProgressError> {
        Self::starting_at_bounded(scope, parameter, size, source, limits, first, 2_147_483_647)
    }

    /// Supplies a source-specific inclusive ceiling, e.g. `u32::MAX` for
    /// unsigned page parameters, or a tighter published page limit.
    pub fn starting_at_bounded(
        scope: PageScope<'a>,
        parameter: SizeParameter,
        size: PageSize,
        source: TotalSource,
        limits: PageLimits,
        first: PageNumber,
        max_page: u32,
    ) -> Result<Self, ProgressError> {
        if first.get() > u64::from(max_page)
            || parameter == SizeParameter::PerPage && size.get() > 100
        {
            return Err(ProgressError::PageRange);
        }
        let strategy = NumberedPagination::new(first, size.get().into(), limits.budget())?;
        Ok(Self {
            traversal: Traversal {
                scope,
                limits,
                size,
                source,
                progress: PageProgress::default(),
            },
            parameter,
            max_page,
            driver: PagerDriver::new(strategy),
        })
    }

    /// Admits one request for this scope. `None` denotes successful completion.
    /// Dropping the returned guard without accepting a page cancels traversal.
    pub fn next_request(
        &mut self,
        scope: PageScope<'_>,
    ) -> Result<Option<NumberedRequest<'_, 'a>>, ProgressError> {
        if scope != self.traversal.scope {
            return Err(ProgressError::ScopeMismatch);
        }
        if self.progress().complete {
            return Ok(None);
        }
        match self.driver.next_request(PagerControl::Continue)? {
            PagerStep::Request(page) => Ok(Some(NumberedRequest {
                pager: self,
                page,
                accepted: false,
            })),
            PagerStep::Complete => Ok(None),
            PagerStep::Cancelled => Err(ProgressError::Cancelled),
        }
    }

    /// Returns counters for accepted pages only.
    #[must_use]
    pub const fn progress(&self) -> PageProgress {
        self.traversal.progress
    }

    /// Permanently stops before another request. Does not report completion.
    pub fn cancel(&mut self) {
        let _ = self.driver.next_request(PagerControl::Cancel);
    }
}

/// A pending numbered request. Rejection or drop is terminal, not a retry.
#[must_use]
pub struct NumberedRequest<'pager, 'scope> {
    pager: &'pager mut NumberedPager<'scope>,
    page: PageNumber,
    accepted: bool,
}

impl NumberedRequest<'_, '_> {
    /// Returns the value of the `page` query parameter.
    #[must_use]
    pub const fn page(&self) -> PageNumber {
        self.page
    }

    /// Returns the exact name and value of the size query parameter.
    #[must_use]
    pub fn size(&self) -> (&'static str, u32) {
        (self.pager.parameter.name(), self.pager.traversal.size.get())
    }

    /// Upper bound for this response, before any tighter operation limits.
    #[must_use]
    pub fn remaining_bytes(&self) -> u64 {
        self.pager.traversal.remaining_bytes()
    }

    /// Checks an echoed position, when supplied, against the pending request.
    pub fn accept_echo(
        self,
        page: PageNumber,
        size: u32,
        observation: PageObservation<'_>,
    ) -> Result<PageProgress, ProgressError> {
        if page != self.page {
            return Err(PaginationError::UnexpectedPosition.into());
        }
        if size != self.size().1 {
            return Err(PaginationError::PageSizeChanged.into());
        }
        self.accept(observation)
    }

    /// Checks exact item count, total stability, snapshot and every budget.
    pub fn accept(
        mut self,
        observation: PageObservation<'_>,
    ) -> Result<PageProgress, ProgressError> {
        let traversal = &mut self.pager.traversal;
        let total = observation.total(traversal)?;
        let size = u64::from(traversal.size.get());
        let offset = self
            .page
            .get()
            .checked_sub(1)
            .and_then(|n| n.checked_mul(size))
            .ok_or(ProgressError::PageRange)?;
        if offset != 0 && total.is_some_and(|count| offset >= count) {
            return Err(PaginationError::InvalidEntryCount.into());
        }
        let entries =
            u64::try_from(observation.entries).map_err(|_| PaginationError::InvalidEntryCount)?;
        let more = total.map_or(entries == size, |count| count.saturating_sub(offset) > size);
        let next = if more {
            let value = self
                .page
                .get()
                .checked_add(1)
                .ok_or(ProgressError::PageRange)?;
            if value > u64::from(self.pager.max_page) {
                return Err(ProgressError::PageRange);
            }
            Some(PageNumber::new(value)?)
        } else {
            None
        };
        let bytes = traversal.check(&observation, more)?;
        let metadata = NumberedPageMetadata::new(self.page, size, None, next, None, total)?;
        let boundary = self.pager.driver.observe(NumberedPageObservation::new(
            metadata,
            observation.entries,
            None,
            observation.snapshot,
        ))?;
        self.accepted = true;
        Ok(traversal.commit(boundary.progress(), bytes, total, boundary.is_terminal()))
    }
}

impl Drop for NumberedRequest<'_, '_> {
    fn drop(&mut self) {
        if !self.accepted {
            self.pager.cancel();
        }
    }
}
