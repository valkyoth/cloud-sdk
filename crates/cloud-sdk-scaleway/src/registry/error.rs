use core::fmt;

use cloud_sdk::transport::TransportFailure;

use super::Challenge;

/// Delivery phase and any observed status survive protocol or adapter failures.
pub type Failure = TransportFailure<Error>;

/// Payload-free validation and execution errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Repository names must include one valid namespace and at least one path component.
    Repository,
    /// Invalid tag.
    Reference,
    /// Unsupported digest algorithm or invalid lexical form.
    InvalidDigest,
    /// Requested, received or calculated digest differed.
    DigestMismatch,
    /// Unexpected content length, declared upload length or descriptor size.
    Size,
    /// Missing, duplicated or invalid response metadata.
    Header,
    /// Invalid or untrusted authentication challenge.
    Challenge,
    /// A redirect, link or returned location failed scope validation.
    Location,
    /// Missing or unsupported representation type.
    Media,
    /// Invalid manifest, index or descriptor.
    Manifest,
    /// Inconsistent acknowledged upload offset, range or chunk size.
    Range,
    /// Invalid destination, scope, repository or session binding.
    Binding,
    /// Invalid request or transport policy.
    Policy,
    /// The one-attempt cost review did not authorize dispatch.
    Cost(cloud_sdk::operation::ExecutionPermitError),
    /// Capacity, allocation, parsing or arithmetic bound reached.
    Limit,
    /// Adapter failed. Inspect the outer delivery phase and status.
    Transport,
    /// Upload source failed or returned invalid progress.
    Source,
    /// HTTP rejection. Only validated machine-readable details are retained.
    Rejected {
        /// First registry error, if the complete document passed validation.
        code: Option<Code>,
        /// Classified challenge, never a URL to follow.
        challenge: Option<Challenge>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Repository => "invalid registry repository",
            Self::Reference => "invalid registry reference",
            Self::InvalidDigest => "invalid or unsupported registry digest",
            Self::DigestMismatch => "registry digest mismatch",
            Self::Size => "registry content size mismatch",
            Self::Header => "invalid registry response header",
            Self::Challenge => "invalid or untrusted registry challenge",
            Self::Location => "invalid or untrusted registry location",
            Self::Media => "unexpected registry media type",
            Self::Manifest => "invalid registry manifest or descriptor",
            Self::Range => "invalid upload range or chunk length",
            Self::Binding => "registry binding mismatch",
            Self::Policy => "registry policy rejected the request",
            Self::Cost(_) => "registry cost approval rejected",
            Self::Limit => "registry capacity exceeded",
            Self::Transport => "registry transport failed",
            Self::Source => "registry upload source failed",
            Self::Rejected { .. } => "registry rejected the request",
        })
    }
}

impl core::error::Error for Error {}

/// OCI Distribution v1.1.1 error codes. Unknown codes confer no permissions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Code {
    /// Blob unknown to registry.
    BlobUnknown,
    /// Invalid upload.
    BlobUploadInvalid,
    /// Unknown or expired upload.
    BlobUploadUnknown,
    /// Supplied digest did not match.
    DigestInvalid,
    /// Unknown manifest dependency.
    ManifestBlobUnknown,
    /// Invalid manifest.
    ManifestInvalid,
    /// Unknown manifest.
    ManifestUnknown,
    /// Invalid repository.
    NameInvalid,
    /// Unknown repository.
    NameUnknown,
    /// Content length mismatch.
    SizeInvalid,
    /// Authentication required.
    Unauthorized,
    /// Access denied.
    Denied,
    /// Unsupported operation.
    Unsupported,
    /// Rate limit reached.
    TooManyRequests,
    /// Other well-formed code.
    Unknown,
}

impl Code {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || !text.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            return None;
        }
        Some(match text {
            "BLOB_UNKNOWN" => Self::BlobUnknown,
            "BLOB_UPLOAD_INVALID" => Self::BlobUploadInvalid,
            "BLOB_UPLOAD_UNKNOWN" => Self::BlobUploadUnknown,
            "DIGEST_INVALID" => Self::DigestInvalid,
            "MANIFEST_BLOB_UNKNOWN" => Self::ManifestBlobUnknown,
            "MANIFEST_INVALID" => Self::ManifestInvalid,
            "MANIFEST_UNKNOWN" => Self::ManifestUnknown,
            "NAME_INVALID" => Self::NameInvalid,
            "NAME_UNKNOWN" => Self::NameUnknown,
            "SIZE_INVALID" => Self::SizeInvalid,
            "UNAUTHORIZED" => Self::Unauthorized,
            "DENIED" => Self::Denied,
            "UNSUPPORTED" => Self::Unsupported,
            "TOOMANYREQUESTS" => Self::TooManyRequests,
            _ => Self::Unknown,
        })
    }
}
