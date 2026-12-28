//! Control API error discriminators and Instance compatibility shapes. See
//! docs/SCALEWAY_CONTROL_EXECUTION.md for the public sources and fallback rules.

use super::{MAX_ERROR_BYTES, WallClockTimestamp, response::retry_after};
use crate::wire::{CodecError, json, scalar::Timestamp};
use cloud_sdk::rate_limit::{RetryAfter, RetryAfterError};
use cloud_sdk::transport::{MediaType, StatusCode, TransportResponse};
use core::fmt;

mod details;
pub use details::ErrorDetail;

#[cfg(test)]
mod tests;

/// Malformed or untyped provider content does not erase HTTP or rate evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorBodyError {
    /// Bytes arrived without evidence of JSON media.
    MissingMedia,
    /// Invalid or over-budget JSON or a malformed recognized error shape.
    Document(CodecError),
}

impl fmt::Display for ErrorBodyError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingMedia => out.write_str("provider error lacks JSON media evidence"),
            Self::Document(error) => error.fmt(out),
        }
    }
}

impl core::error::Error for ErrorBodyError {}

/// Owned observations from a committed, admitted 4xx/5xx response.
/// A malformed rate field cannot hide the error document, or vice versa.
pub struct ProviderError {
    status: StatusCode,
    retry_after: Result<Option<RetryAfter>, RetryAfterError>,
    request_id_present: bool,
    document: Result<Option<ErrorDocument>, ErrorBodyError>,
}

impl ProviderError {
    pub(super) fn decode(view: TransportResponse<'_, '_>, wall: WallClockTimestamp) -> Self {
        let document = if view.body().is_empty() {
            Ok(None)
        } else if matches!(view.content_type(), Ok(Some(media)) if media.matches(MediaType::JSON)) {
            ErrorDocument::decode(view.body())
                .map(Some)
                .map_err(ErrorBodyError::Document)
        } else {
            Err(ErrorBodyError::MissingMedia)
        };
        Self {
            status: view.status(),
            retry_after: retry_after(view.headers(), wall),
            request_id_present: view.with_request_id(|id| id.is_some()),
            document,
        }
    }

    /// Actual client or server error status, independent of JSON claims.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// Exact retry information, absent or malformed. Never authorizes replay.
    pub const fn retry_after(&self) -> Result<Option<RetryAfter>, RetryAfterError> {
        self.retry_after
    }

    /// Whether a protected request identifier was observed. Its bytes do not
    /// outlive the failing response.
    #[must_use]
    pub const fn request_id_present(&self) -> bool {
        self.request_id_present
    }

    /// A valid error envelope, no body, or an explicit decoding failure.
    pub fn document(&self) -> Result<Option<&ErrorDocument>, ErrorBodyError> {
        self.document
            .as_ref()
            .map(Option::as_ref)
            .map_err(|error| *error)
    }

    /// Convenience classification. Use [Self::document] to distinguish missing
    /// and malformed documents.
    #[must_use]
    pub fn kind(&self) -> Option<ErrorKind> {
        self.document().ok().flatten().map(ErrorDocument::kind)
    }
}

impl fmt::Debug for ProviderError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("ProviderError")
            .field("status", &self.status)
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

/// Recognized Scaleway control API envelope. Never guessed from HTTP status,
/// localized messages, resource names or untrusted error descriptions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// One or more arguments failed validation.
    InvalidArguments,
    /// A resource quota has been exceeded.
    QuotasExceeded,
    /// Resource not in the required state.
    TransientState,
    /// The identified resource was not found.
    NotFound,
    /// The resource is locked.
    Locked,
    /// Required permissions are missing.
    PermissionsDenied,
    /// Requested capacity is unavailable.
    OutOfStock,
    /// The resource expired.
    ResourceExpired,
    /// Authentication was denied.
    DeniedAuthentication,
    /// A remote prerequisite failed.
    PreconditionFailed,
    /// Legacy Instance unknown-resource response.
    UnknownResource,
    /// Legacy Instance field-oriented validation or quota error.
    InvalidRequest,
    /// A newer, unrecognized discriminator.
    Other,
    /// An error message without a discriminator.
    MessageOnly,
}

impl ErrorKind {
    fn parse(value: &str) -> Result<Self, CodecError> {
        Ok(match value {
            "" => return Err(CodecError::InvalidVariant),
            "invalid_arguments" => Self::InvalidArguments,
            "quotas_exceeded" => Self::QuotasExceeded,
            "transient_state" => Self::TransientState,
            "not_found" => Self::NotFound,
            "locked" => Self::Locked,
            "permissions_denied" => Self::PermissionsDenied,
            "out_of_stock" => Self::OutOfStock,
            "resource_expired" => Self::ResourceExpired,
            "denied_authentication" => Self::DeniedAuthentication,
            "precondition_failed" => Self::PreconditionFailed,
            "unknown_resource" => Self::UnknownResource,
            "invalid_request_error" => Self::InvalidRequest,
            _ => Self::Other,
        })
    }
}

/// Protected provider error text available only during inspection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorField {
    /// Original discriminator, including an unknown one.
    Type,
    /// Provider-supplied diagnostic, possibly sensitive.
    Message,
    /// Resource category.
    Resource,
    /// Affected resource identity.
    ResourceId,
    /// State reported by a transient-state failure.
    CurrentState,
    /// Authentication method.
    Method,
    /// Authentication failure reason.
    Reason,
    /// Failed prerequisite identifier.
    Precondition,
    /// Provider assistance text.
    HelpMessage,
}

impl ErrorField {
    const fn name(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Message => "message",
            Self::Resource => "resource",
            Self::ResourceId => "resource_id",
            Self::CurrentState => "current_state",
            Self::Method => "method",
            Self::Reason => "reason",
            Self::Precondition => "precondition",
            Self::HelpMessage => "help_message",
        }
    }
}

/// Validated, cleanup-owned provider error. Text is untrusted and may contain
/// request data. Inspection never exposes the underlying JSON tree.
pub struct ErrorDocument {
    kind: ErrorKind,
    root: json::Value,
    expired_since: Option<Timestamp>,
}

impl ErrorDocument {
    fn decode(body: &[u8]) -> Result<Self, CodecError> {
        let root = json::decode(body, MAX_ERROR_BYTES)?;
        let kind = match root.get("type")? {
            Some(value) => value.with_text(ErrorKind::parse)??,
            None => {
                if root.required("message")?.with_text(str::is_empty)? {
                    return Err(CodecError::InvalidJson);
                }
                ErrorKind::MessageOnly
            }
        };
        for field in [
            ErrorField::Message,
            ErrorField::Resource,
            ErrorField::ResourceId,
            ErrorField::CurrentState,
            ErrorField::Method,
            ErrorField::Reason,
            ErrorField::Precondition,
            ErrorField::HelpMessage,
        ] {
            if let Some(value) = root.get(field.name())? {
                value.with_text(|_| ())?;
            }
        }
        let expired_since = root
            .get("expired_since")?
            .map(|value| value.with_text(Timestamp::parse)?)
            .transpose()?;
        let document = Self {
            kind,
            root,
            expired_since,
        };
        // Validate the entire recognized envelope before allowing inspection
        // of any details, including fields after a well-formed prefix.
        document.visit_details(|_| {})?;
        Ok(document)
    }

    /// Validated discriminator, independent of the status code.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Reported expiry time, when supplied.
    #[must_use]
    pub const fn expired_since(&self) -> Option<Timestamp> {
        self.expired_since
    }

    /// Inspect a named field without exposing request IDs, workspace or raw bytes.
    ///
    /// ```compile_fail
    /// use cloud_sdk_scaleway::control::execute::{ErrorDocument, ErrorField};
    /// fn escape(doc: &ErrorDocument) -> Option<&str> {
    ///     doc.with_text(ErrorField::Message, |s| s).ok().flatten()
    /// }
    /// ```
    pub fn with_text<R>(
        &self,
        field: ErrorField,
        inspect: impl FnOnce(&str) -> R,
    ) -> Result<Option<R>, CodecError> {
        self.root
            .get(field.name())?
            .map(|value| value.with_text(inspect))
            .transpose()
    }
}

impl fmt::Debug for ErrorDocument {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("ErrorDocument")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
