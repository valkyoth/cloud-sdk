use cloud_sdk::pagination::{
    CursorDigest, CursorHistory, OffsetPageMetadata, OffsetPageObservation, OffsetPagination,
    PagerControl, PagerDriver, PagerStep, PaginationCursor, PaginationError,
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::fmt;

use super::page::Traversal;
use super::{
    PageLimits, PageObservation, PageProgress, PageScope, PageSize, ProgressError, TotalSource,
};

/// Operation-selected cursor semantics, never inferred from response shape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorKind {
    /// `page_token` with `page_size`; missing/null next token is terminal.
    PageToken,
    /// Batch listing: `after` with `limit`, explicit `has_more` and last UUID.
    After,
    /// A protocol-specific opaque cursor. The operation owns wire field names.
    Opaque,
}

/// One pending opaque response token with caller-produced history evidence.
/// The caller must compute a reviewed collision-resistant 32-byte digest
/// over exactly the supplied bytes. The SDK also compares the bytes themselves.
pub struct NextCursor<'a> {
    scope: PageScope<'a>,
    token: PaginationCursor<'a>,
    digest: CursorDigest,
}

impl<'a> NextCursor<'a> {
    /// Transfers a nonempty decoded value to cleanup-owning scratch. Clears
    /// the source on every path. No URL parsing, decoding or trimming occurs.
    pub fn transfer_from(
        scope: PageScope<'a>,
        decoded: &mut [u8],
        scratch: &'a mut [u8],
        limits: PageLimits,
        digest: impl FnOnce(&[u8]) -> CursorDigest,
    ) -> Result<Self, ProgressError> {
        let token = PaginationCursor::transfer_from(decoded, scratch, limits.pages)?;
        let digest = token.with_cursor(|bytes| {
            if !bytes.iter().all(u8::is_ascii_graphic)
                || bytes.starts_with(b"/")
                || bytes.starts_with(b"?")
                || bytes.contains(&b'#')
                || bytes.contains(&b'\\')
                || bytes.windows(3).any(|window| window == b"://")
            {
                return Err(ProgressError::InvalidCursor);
            }
            Ok(digest(bytes))
        })?;
        Ok(Self {
            scope,
            token,
            digest,
        })
    }
}

impl fmt::Debug for NextCursor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NextCursor([redacted])")
    }
}

/// Single-owner cursor traversal. Uses a neutral offset
/// strategy for exact cumulative item progress; offsets never go on the wire.
pub struct CursorPager<'a, 'storage> {
    traversal: Traversal<'a>,
    kind: CursorKind,
    driver: PagerDriver<OffsetPagination>,
    history: Option<CursorHistory<'storage>>,
    current: SecretBuffer<'storage>,
    len: usize,
    started: bool,
}

impl<'a, 'storage> CursorPager<'a, 'storage> {
    /// Takes scratch for the active token and a separate exact history.
    /// Both buffers clear on cancellation, completion, construction failure
    /// or drop. Insufficient history space fails closed, never evicts entries.
    pub fn new(
        scope: PageScope<'a>,
        kind: CursorKind,
        size: PageSize,
        source: TotalSource,
        limits: PageLimits,
        current: &'storage mut [u8],
        history: &'storage mut [u8],
    ) -> Result<Self, ProgressError> {
        let mut current = SecretBuffer::new(current);
        sanitize_bytes(current.as_mut_slice());
        let history = CursorHistory::new(history, limits.pages.max_requests())?;
        if current.as_slice().len() < limits.pages.max_state_bytes() {
            return Err(PaginationError::OutputTooSmall.into());
        }
        if kind == CursorKind::After && size.get() > 100 {
            return Err(ProgressError::PageRange);
        }
        let strategy = OffsetPagination::new(0, size.get().into(), limits.budget())?;
        Ok(Self {
            traversal: Traversal {
                scope,
                limits,
                size,
                source,
                progress: PageProgress::default(),
            },
            kind,
            driver: PagerDriver::new(strategy),
            history: Some(history),
            current,
            len: 0,
            started: false,
        })
    }

    /// Starts a fresh bounded traversal at a previously admitted token.
    /// Provide the exact number of entries preceding the next page, not an
    /// estimated offset. The prefix affects total validation but is not
    /// charged to this traversal's counters. History starts with this token.
    pub fn start_after(
        mut self,
        cursor: NextCursor<'_>,
        prior_items: u64,
    ) -> Result<Self, ProgressError> {
        if self.driver.is_terminal() {
            return Err(ProgressError::Cancelled);
        }
        if self.started || self.len != 0 || prior_items == 0 {
            return Err(ProgressError::InvalidCursor);
        }
        self.remember(&cursor)?;
        let strategy = OffsetPagination::new(
            prior_items,
            self.traversal.size.get().into(),
            self.traversal.limits.budget(),
        )?;
        self.driver = PagerDriver::new(strategy);
        Ok(self)
    }

    /// Admits one request. A fresh traversal has no token; `None` in the
    /// return value means the final page was already accepted.
    pub fn next_request(
        &mut self,
        scope: PageScope<'_>,
    ) -> Result<Option<CursorRequest<'_, 'a, 'storage>>, ProgressError> {
        if scope != self.traversal.scope {
            return Err(ProgressError::ScopeMismatch);
        }
        if self.progress().complete {
            return Ok(None);
        }
        self.started = true;
        match self.driver.next_request(PagerControl::Continue)? {
            PagerStep::Request(offset) => Ok(Some(CursorRequest {
                pager: self,
                offset,
                accepted: false,
            })),
            PagerStep::Complete => Ok(None),
            PagerStep::Cancelled => Err(ProgressError::Cancelled),
        }
    }

    /// Returns only accepted page, entry and byte counts.
    #[must_use]
    pub const fn progress(&self) -> PageProgress {
        self.traversal.progress
    }

    /// Stops permanently and erases active and historical cursors immediately.
    pub fn cancel(&mut self) {
        let _ = self.driver.next_request(PagerControl::Cancel);
        self.clear();
    }

    fn clear(&mut self) {
        self.history = None;
        sanitize_bytes(self.current.as_mut_slice());
        self.len = 0;
    }

    fn remember(&mut self, next: &NextCursor<'_>) -> Result<(), ProgressError> {
        if self.traversal.scope != next.scope {
            return Err(ProgressError::ScopeMismatch);
        }
        next.token.with_cursor(|bytes| {
            if bytes.len() > self.traversal.limits.pages.max_state_bytes() {
                return Err(PaginationError::StateTooLong.into());
            }
            if self.kind == CursorKind::After && !canonical_uuid(bytes) {
                return Err(ProgressError::InvalidCursor);
            }
            self.history
                .as_mut()
                .ok_or(ProgressError::Cancelled)?
                .observe(&next.token, next.digest)?;
            sanitize_bytes(self.current.as_mut_slice());
            self.current
                .as_mut_slice()
                .get_mut(..bytes.len())
                .ok_or(PaginationError::OutputTooSmall)?
                .copy_from_slice(bytes);
            self.len = bytes.len();
            Ok(())
        })
    }
}

fn canonical_uuid(bytes: &[u8]) -> bool {
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_digit() || matches!(*byte, b'a'..=b'f')
            }
        })
}

/// Exclusive cursor request. Dropping it unclassified cancels the traversal.
#[must_use]
pub struct CursorRequest<'pager, 'scope, 'storage> {
    pager: &'pager mut CursorPager<'scope, 'storage>,
    offset: u64,
    accepted: bool,
}

impl CursorRequest<'_, '_, '_> {
    /// Returns the selected operation profile.
    #[must_use]
    pub const fn kind(&self) -> CursorKind {
        self.pager.kind
    }

    /// Returns the fixed request size.
    #[must_use]
    pub const fn size(&self) -> u32 {
        self.pager.traversal.size.get()
    }

    /// Returns the remaining aggregate response byte allowance.
    #[must_use]
    pub fn remaining_bytes(&self) -> u64 {
        self.pager.traversal.remaining_bytes()
    }

    /// Supplies exact bytes to a trusted request encoder. Send as one encoded
    /// field, never an authority, target or raw query. `None` is the first page.
    ///
    /// ```compile_fail
    /// use cloud_sdk_scaleway::progress::CursorRequest;
    /// fn leak(request: &CursorRequest<'_, '_, '_>) -> Option<&'static [u8]> {
    ///     request.with_cursor(|bytes| bytes)
    /// }
    /// ```
    pub fn with_cursor<R>(&self, encode: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let value = self.pager.current.as_slice().get(..self.pager.len);
        encode(value.filter(|bytes| !bytes.is_empty()))
    }

    // Keep an encoded query borrowed from this request until an async read
    // finishes. The consuming accept call cannot run while this borrow lives.
    #[cfg(feature = "control")]
    pub(crate) fn query_value(&self) -> Result<Option<&str>, ProgressError> {
        if self.pager.len == 0 {
            return Ok(None);
        }
        let value = self
            .pager
            .current
            .as_slice()
            .get(..self.pager.len)
            .ok_or(ProgressError::InvalidCursor)?;
        core::str::from_utf8(value)
            .map(Some)
            .map_err(|_| ProgressError::InvalidCursor)
    }

    /// Accepts one decoded page and consumes the next token, if present.
    /// For `After`, supply `Some(has_more)` and only provide the checked last
    /// batch ID as a cursor when true. A supplied flag must always match.
    pub fn accept(
        mut self,
        observation: PageObservation<'_>,
        next: Option<NextCursor<'_>>,
        has_more: Option<bool>,
    ) -> Result<PageProgress, ProgressError> {
        let more = next.is_some();
        if self.kind() == CursorKind::After && has_more.is_none()
            || has_more.is_some_and(|flag| flag != more)
        {
            return Err(ProgressError::InvalidCursor);
        }
        if more && observation.entries == 0 {
            return Err(PaginationError::EmptyPageWithContinuation.into());
        }
        let traversal = &self.pager.traversal;
        let total = observation.total(traversal)?;
        let bytes = traversal.check(&observation, more)?;
        let entries =
            u64::try_from(observation.entries).map_err(|_| PaginationError::InvalidEntryCount)?;
        let end = self
            .offset
            .checked_add(entries)
            .ok_or(PaginationError::InvalidEntryCount)?;
        let metadata =
            OffsetPageMetadata::new(self.offset, self.size().into(), more.then_some(end), total)?;
        // Stage history first. Any later rejection drops this guard, erases
        // staged bytes and stops without advancing the neutral counters.
        if let Some(next) = &next {
            self.pager.remember(next)?;
        }
        let boundary = self.pager.driver.observe(OffsetPageObservation::new(
            metadata,
            observation.entries,
            None,
            observation.snapshot,
        ))?;
        if !more {
            self.pager.clear();
        }
        self.accepted = true;
        Ok(self
            .pager
            .traversal
            .commit(boundary.progress(), bytes, total, boundary.is_terminal()))
    }
}

impl Drop for CursorRequest<'_, '_, '_> {
    fn drop(&mut self) {
        if !self.accepted {
            self.pager.cancel();
        }
    }
}
