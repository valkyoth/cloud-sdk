use crate::{credentials::CredentialError, endpoint::EndpointError};
use cloud_sdk::{
    operation::ResponsePolicyError,
    transport::{StreamExecutionError, TransferError, TransportFailure},
};
use core::fmt;

/// Payload-free failure while binding or preparing a data-plane attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DataError {
    /// An actual endpoint or routing check failed.
    Endpoint(EndpointError),
    /// The prepared operation did not match the independently bound target.
    Operation,
    /// The credential family is not admitted for this destination.
    Family,
    /// A caller field attempted to supply authentication, coding or routing.
    Field,
    /// The stream policy, body or selected execution method was inconsistent.
    Stream,
    /// The stored generation, scope, or caller clock was rejected.
    Credential(CredentialError),
    /// The exact credential does not fit the transport field.
    Encoding,
    /// A neutral transfer precondition was violated.
    Transport(TransferError),
    /// Signature generation, opening or lifetime verification failed.
    #[cfg(feature = "sigv4")]
    Signing(crate::signing::SigningError),
}

impl fmt::Display for DataError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Endpoint(_) => "Scaleway transfer endpoint rejected",
            Self::Operation => "Scaleway transfer operation binding rejected",
            Self::Family => "Scaleway transfer credential family rejected",
            Self::Field => "Scaleway transfer field rejected",
            Self::Stream => "Scaleway stream policy rejected",
            Self::Credential(_) => "Scaleway transfer credential rejected",
            Self::Encoding => "Scaleway transfer credential encoding failed",
            Self::Transport(_) => "Scaleway transfer preparation failed",
            #[cfg(feature = "sigv4")]
            Self::Signing(_) => "Scaleway transfer signing failed",
        })
    }
}

impl core::error::Error for DataError {}

/// Classified transfer cause. Executor and sink payloads are never formatted.
#[derive(Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum TransferFailure<E> {
    /// A local binding, generation or preparation check failed.
    Admission(DataError),
    /// The trusted transport or a stream callback failed.
    Execution(E),
    /// The bounded upload response failed the prepared operation's policy.
    Response(ResponsePolicyError),
}

impl<E> fmt::Display for TransferFailure<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(error) => error.fmt(out),
            Self::Execution(_) => out.write_str("Scaleway transfer execution failed"),
            Self::Response(error) => error.fmt(out),
        }
    }
}

impl<E> fmt::Debug for TransferFailure<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}

impl<E> core::error::Error for TransferFailure<E> {}

/// An upload error with delivery phase and any observed HTTP status.
pub type UploadFailure<H> = TransportFailure<TransferFailure<H>>;

/// A download error retaining transport, progress or transactional sink cause.
pub type DownloadFailure<H, D> = UploadFailure<StreamExecutionError<H, D>>;

pub(super) fn not_sent<E>(error: DataError) -> UploadFailure<E> {
    TransportFailure::not_sent(TransferFailure::Admission(error))
}
