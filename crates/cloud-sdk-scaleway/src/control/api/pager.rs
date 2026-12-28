use super::schema::{Collection, Paging, Total};
use super::*;
use crate::control::{ControlClient, execute::WallClockTimestamp};
use crate::progress::{
    CursorKind, CursorPager, CursorRequest, NumberedPager, NumberedRequest, PageLimits,
    PageProgress, PageScope, PageSize, ProgressError, RateScope, SizeParameter, TotalSource,
};
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
    ScopeValue,
};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified, DeliveryPhase};
use cloud_sdk_sanitization::sanitize_bytes;

mod advance;
mod selection;
mod step;

/// Scratch for one traversal. Choose the variant indicated by [`OperationInfo::pagination`].
pub enum PageStorage<'a> {
    /// No opaque cursor is used.
    Numbered,
    /// Separate active-token and exact history storage. Both are cleared on
    /// entry and drop. See [`CursorPager`] for sizes.
    Cursor {
        /// Receives the current token.
        current: &'a mut [u8],
        /// Receives the bounded history; old tokens are never evicted.
        history: &'a mut [u8],
    },
}

/// Errors distinguish failure before sending from failure after a response.
#[non_exhaustive]
pub enum PageError<E> {
    /// Invalid operation, filter or encoded request.
    Contract(ContractError),
    /// A traversal cannot begin or continue with this budget.
    Before(ProgressError),
    /// The single approved read failed.
    Call(CallError<E>),
    /// A provider observation cannot be committed to this traversal.
    After(ProgressError),
    /// Unable to reserve temporary cursor storage after decoding a response.
    Allocation,
}

impl<E> fmt::Display for PageError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Contract(_) => "invalid Scaleway page selection",
            Self::Before(_) => "Scaleway traversal cannot advance",
            Self::Call(error) => return error.fmt(out),
            Self::After(_) => "Scaleway page observation rejected",
            Self::Allocation => "Scaleway cursor allocation failed",
        })
    }
}
impl<E> fmt::Debug for PageError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}
impl<E> core::error::Error for PageError<E> {}
impl<E: DeliveryClassified> DeliveryClassified for PageError<E> {
    fn delivery_phase(&self) -> DeliveryPhase {
        match self {
            Self::Contract(_) | Self::Before(_) => DeliveryPhase::NotSent,
            Self::Call(e) => e.delivery_phase(),
            Self::After(_) | Self::Allocation => DeliveryPhase::ResponseStarted,
        }
    }
}

enum Driver<'a> {
    Numbered(NumberedPager<'a>),
    Cursor(CursorPager<'a, 'a>),
}

enum Pending<'b, 'a> {
    Numbered(NumberedRequest<'b, 'a>),
    Cursor(CursorRequest<'b, 'a, 'a>),
}

/// Caller-paced, single-owner reads. Owns the exact immutable filters and borrows
/// one client, so observations from another operation or selection cannot enter.
/// Each step makes at most one call. Failed or cancelled steps stop the pager.
#[must_use]
pub struct ReadPager<'a, T, O: Operation> {
    client: &'a ControlClient<'a, T>,
    selection: Record<'a, O>,
    intent: Intent<'a>,
    scope: PageScope<'a>,
    limits: PageLimits,
    driver: Driver<'a>,
}

impl<T, O: Operation> fmt::Debug for ReadPager<'_, T, O> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ReadPager([redacted])")
    }
}

impl<T: BoundTransport> ControlClient<'_, T> {
    /// Bind one uncharged listing to its official traversal profile. Omit
    /// position and size fields from `selection`, except for the required
    /// `page = 1` on [`domain::v2beta1::registrar::ListInboundTransfers`].
    /// Invoice files, billable calls and non-paginated reads are never accepted.
    pub fn pages<'a, O: Operation>(
        &'a self,
        selection: Record<'a, O>,
        intent: Intent<'a>,
        size: u32,
        limits: PageLimits,
        mut storage: PageStorage<'a>,
    ) -> core::result::Result<ReadPager<'a, T, O>, PageError<core::convert::Infallible>> {
        if let PageStorage::Cursor { current, history } = &mut storage {
            sanitize_bytes(current);
            sanitize_bytes(history);
        }
        let spec = &O::SPEC;
        spec.verify(self.destination())
            .map_err(PageError::Contract)?;
        let invalid = || PageError::Contract(ContractError::Combination);
        if spec.risk != Risk::Read || spec.method != Method::Get {
            return Err(invalid());
        }
        let selection = selection::filters(selection).map_err(PageError::Contract)?;
        let profile = spec
            .pages
            .filter(|p| p.kind != Collection::File)
            .ok_or_else(invalid)?;
        let size = PageSize::bounded(size, profile.maximum).map_err(PageError::Before)?;
        let account = self.destination().account();
        let org = account.organization().map(|id| id.as_str());
        let project = account.project().map(|id| id.as_str());
        let partition =
            ScopeValue::new(org.or(project).unwrap_or("unscoped")).map_err(|_| invalid())?;
        let mut rate = RateScope::new(spec.service, partition);
        if let Some(project) = project {
            rate = rate.with_partition(ScopeValue::new(project).map_err(|_| invalid())?);
        }
        // Scope never escapes: the owned record, not a caller-supplied hash
        // or identifier, pins the path and every filter across requests.
        let scope = PageScope::new(
            rate,
            spec.operation,
            self.destination().identity(),
            ScopeValue::new(spec.key).map_err(|_| invalid())?,
        )
        .map_err(PageError::Before)?;
        let source = match profile.total {
            Total::Body => TotalSource::Body,
            Total::Header => TotalSource::Header,
            Total::Absent => TotalSource::Absent,
        };
        let driver = match (profile.style, storage) {
            (Paging::PageToken, PageStorage::Cursor { current, history }) => Driver::Cursor(
                CursorPager::new(
                    scope,
                    CursorKind::PageToken,
                    size,
                    source,
                    limits,
                    current,
                    history,
                )
                .map_err(PageError::Before)?,
            ),
            (Paging::PerPage | Paging::PageSize, PageStorage::Numbered) => {
                let parameter = if profile.style == Paging::PerPage {
                    SizeParameter::PerPage
                } else {
                    SizeParameter::PageSize
                };
                Driver::Numbered(
                    NumberedPager::new(scope, parameter, size, source, limits)
                        .map_err(PageError::Before)?,
                )
            }
            _ => return Err(invalid()),
        };
        Ok(ReadPager {
            client: self,
            selection,
            intent,
            scope,
            limits,
            driver,
        })
    }
}
