use super::{ExecuteError, WallClockTimestamp};
use crate::progress::ProgressError;
use cloud_sdk::operation::CheckedResponseGuard;
use cloud_sdk::rate_limit::{RetryAfter, RetryAfterError};
use cloud_sdk::transport::{ResponseHeaders, StatusCode};

/// Checked, owned metadata. Pagination still validates the body total, scope,
/// links and cursor against the particular request and traversal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Metadata {
    /// The actual admitted HTTP status.
    pub status: StatusCode,
    /// Exact provider total, if supplied.
    pub total_count: Option<u64>,
    /// A delay or date, never an instruction to retry automatically.
    pub retry_after: Option<RetryAfter>,
}

/// Checked success borrowing only the caller's response storage. The success
/// decoder must still enforce the source-specific response schema.
#[must_use]
pub struct Response<'b> {
    checked: CheckedResponseGuard<'b>,
    metadata: Metadata,
}

impl<'b> Response<'b> {
    pub(super) fn new<E>(
        checked: CheckedResponseGuard<'b>,
        wall: WallClockTimestamp,
    ) -> Result<Self, ExecuteError<E>> {
        let status = checked.status();
        let metadata = checked
            .with_headers(|headers| {
                Ok(Metadata {
                    status,
                    retry_after: retry_after(headers, wall).map_err(ProgressError::RetryAfter)?,
                    total_count: headers
                        .get("x-total-count")
                        .map(|h| total(h.value()))
                        .transpose()?,
                })
            })
            .map_err(|error| ExecuteError::Metadata { status, error })?;
        Ok(Self { checked, metadata })
    }

    /// Copy the checked status, total and rate information before decoding.
    #[must_use]
    pub const fn metadata(&self) -> Metadata {
        self.metadata
    }

    /// Inspect body, protected ID or retained headers using the guard's scoped views.
    #[must_use]
    pub const fn checked(&self) -> &CheckedResponseGuard<'b> {
        &self.checked
    }

    /// Pass the cleanup-owning success guard to the generated decoder.
    #[must_use]
    pub fn into_checked(self) -> CheckedResponseGuard<'b> {
        self.checked
    }
}

pub(super) fn retry_after(
    headers: &ResponseHeaders<'_>,
    wall: WallClockTimestamp,
) -> Result<Option<RetryAfter>, RetryAfterError> {
    headers
        .get("retry-after")
        .map(|h| RetryAfter::parse(h.value(), wall))
        .transpose()
}

fn total(bytes: &[u8]) -> Result<u64, ProgressError> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(ProgressError::InvalidHeader);
    }
    core::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or(ProgressError::InvalidHeader)
}
