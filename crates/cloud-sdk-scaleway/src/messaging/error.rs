use crate::wire::CodecError;
use core::fmt;

/// Bounded classification of remote errors. No server-controlled text is logged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FaultKind {
    /// Permission or authentication failure.
    Denied,
    /// Provider could not locate the named resource.
    NotFound,
    /// Invalid request or parameter.
    Invalid,
    /// Receipt handle is invalid or the message is no longer in flight.
    Receipt,
    /// Resource state or another operation conflicts with the request.
    Conflict,
    /// A resource count or account quota was exceeded.
    Quota,
    /// Provider reports that the operation is unsupported.
    Unsupported,
    /// Rate limit or throttling.
    Throttled,
    /// Provider reported a server-side failure.
    Server,
    /// No reviewed classification matched the provider's error.
    Other,
}

impl FaultKind {
    // Botocore uses error.code on SNS, but SQS shape names and historical
    // AWS Query codes can differ. This is diagnostic only, never retry policy.
    pub(super) fn classify(code: &str) -> Self {
        match code.strip_prefix("AWS.SimpleQueueService.").unwrap_or(code) {
            "AccessDenied"
            | "AccessDeniedException"
            | "AuthorizationError"
            | "InvalidSecurity"
            | "SignatureDoesNotMatch"
            | "InvalidClientTokenId" => Self::Denied,
            "NotFound" | "QueueDoesNotExist" | "NonExistentQueue" => Self::NotFound,
            "InvalidParameter"
            | "InvalidParameterValue"
            | "ParameterValueInvalid"
            | "InvalidAttributeName"
            | "InvalidAttributeValue"
            | "InvalidAddress"
            | "InvalidBatchEntryId"
            | "InvalidMessageContents"
            | "InvalidIdFormat"
            | "BatchEntryIdsNotDistinct"
            | "BatchRequestTooLong"
            | "EmptyBatchRequest"
            | "TooManyEntriesInBatchRequest"
            | "ValidationException" => Self::Invalid,
            "MessageNotInflight" | "ReceiptHandleIsInvalid" => Self::Receipt,
            "ConcurrentAccess"
            | "InvalidState"
            | "EndpointDisabled"
            | "PurgeQueueInProgress"
            | "QueueDeletedRecently"
            | "QueueNameExists" => Self::Conflict,
            "OverLimit" | "SubscriptionLimitExceeded" | "TopicLimitExceeded" => Self::Quota,
            "UnsupportedOperation" => Self::Unsupported,
            "Throttling" | "RequestThrottled" | "Throttled" => Self::Throttled,
            "InternalError" | "InternalFailure" | "ServiceUnavailable" => Self::Server,
            _ => Self::Other,
        }
    }
}

/// Parsed service error. A status or code alone never authorizes replay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fault {
    /// Observed HTTP status.
    pub status: u16,
    /// Known fault category, or Other.
    pub kind: FaultKind,
    /// Whether the service marked the failure as Sender.
    pub sender: bool,
}

/// Local admission, serialization and checked-response failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// The caller's approval, remote precondition or plan binding failed C13.
    Workflow(crate::workflow::WorkflowError),
    /// Local confirmation nonce is zero or no newer than this session's high-water mark.
    Nonce,
    /// A previous uncertain action requires explicit reconciliation.
    PendingReconciliation,
    /// Authorization delay, clock ordering, credential headroom or deadline failed.
    Deadline,
    /// The caller stopped this operation at a cooperative checkpoint.
    Cancelled,
    /// The protected product credential could not be admitted.
    Credential(crate::credentials::CredentialError),
    /// The bound header signing or exact wire handoff failed.
    Signing,
    /// A transport attempt failed. Consult the session's last submission.
    Transport,
    /// Input grammar, range or relationship failed.
    Invalid,
    /// A local or service budget was exceeded.
    Limit,
    /// An allocation failed.
    Allocation,
    /// The caller did not authorize this exact operation and effect.
    Intent,
    /// The bound product credential lacks all applicable permission bits.
    Permission,
    /// Identity, service, origin or project mismatch.
    Scope,
    /// Provider policy does not admit the requested capability.
    Unsupported,
    /// Duplicate logical input or response identity.
    Duplicate,
    /// The request and response do not correlate.
    Mismatch,
    /// Malformed or unexpected service output.
    Response,
    /// Missing or unsupported response Content-Type.
    MediaType,
    /// Non-success status without a checked service error.
    Status(u16),
    /// A parsed AWS Query error envelope.
    Service(Fault),
    /// Low-level bounded wire failure.
    Wire(CodecError),
}

impl From<CodecError> for Error {
    fn from(error: CodecError) -> Self {
        Self::Wire(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Workflow(_) => "messaging review rejected",
            Self::Nonce => "invalid messaging submission nonce",
            Self::PendingReconciliation => "messaging reconciliation required",
            Self::Deadline => "messaging window or deadline rejected",
            Self::Cancelled => "messaging operation cancelled",
            Self::Credential(_) => "messaging credential rejected",
            Self::Signing => "messaging signer rejected request",
            Self::Transport => "messaging transport failed",
            Self::Invalid => "invalid messaging parameter",
            Self::Limit => "messaging limit exceeded",
            Self::Allocation => "messaging allocation failed",
            Self::Intent => "messaging intent mismatch",
            Self::Permission => "insufficient messaging permission",
            Self::Scope => "messaging resource scope mismatch",
            Self::Unsupported => "unsupported messaging capability",
            Self::Duplicate => "duplicate messaging entry",
            Self::Mismatch => "messaging response mismatch",
            Self::Response => "invalid messaging response",
            Self::MediaType => "unexpected messaging media type",
            Self::Status(_) => "unexpected messaging status",
            Self::Service(_) => "messaging service error",
            Self::Wire(_) => "messaging wire error",
        })
    }
}

impl core::error::Error for Error {}
