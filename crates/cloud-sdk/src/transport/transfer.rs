//! Origin-bound handoff for a single provider-authorized finite HTTP transfer.

use core::fmt;

use super::{
    EndpointIdentity, EndpointScheme, HeaderName, HeaderSensitivity, HeaderValue,
    MAX_REQUEST_HEADER_BYTES, MAX_REQUEST_HEADERS, RequestHeaders, RequestQuery, StreamFraming,
    StreamKind, StreamPolicy, StreamSinkMode, TransportRequest,
};
use crate::Method;

mod executor;
pub use executor::{
    AsyncTransferExecutor, BlockingTransferExecutor, DownloadFailure, LocalTransferExecutor,
};

/// One complete authorization mechanism supplied by trusted provider code.
///
/// The caller owns protected backing storage and must validate the credential's
/// family, lifetime, service, audience, destination and operation authority.
#[derive(Clone, Copy)]
pub enum TransferAuthorization<'a> {
    /// The exact target already contains a provider-validated signed query.
    /// No credential header may accompany it. The provider verifies signature
    /// parameters, signed fields, expiry and resource; the executor never signs.
    PresignedQuery,
    /// Exact preformatted Authorization field, including any scheme or signature.
    Authorization(HeaderValue<'a>),
    /// A single unprefixed product token in a provider-selected extension field.
    Named {
        /// A static credential extension such as `X-Api-Key`.
        name: &'static str,
        /// The unmodified, unprefixed token.
        value: HeaderValue<'a>,
    },
}

impl fmt::Debug for TransferAuthorization<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TransferAuthorization([redacted])")
    }
}

/// Rejected transfer preparation. No I/O has taken place.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferError {
    /// Credentialed transfers require HTTPS.
    HttpsRequired,
    /// The credential name or value was not admitted.
    InvalidCredential,
    /// Header ownership, coding or aggregate limits were violated.
    InvalidHeaders,
    /// The request, framing, stream kind or sink visibility is inconsistent.
    InvalidPolicy,
}

impl_static_error!(TransferError,
    Self::HttpsRequired => "transfer requires HTTPS",
    Self::InvalidCredential => "transfer credential was rejected",
    Self::InvalidHeaders => "transfer headers were rejected",
    Self::InvalidPolicy => "transfer request and stream policy disagree",
);

/// Immutable, one-shot input for trusted transfer executors.
///
/// This is the transport handoff after provider authorization, not a mutation
/// permit or a signer. The provider must bind the supplied request, destination,
/// declared length and actual source bytes to its signing and consent policy.
/// A separate body slice is forbidden. Execution consumes this value.
pub struct PreparedTransfer<'a> {
    expected: EndpointIdentity<'a>,
    request: TransportRequest<'a>,
    authorization: TransferAuthorization<'a>,
    policy: StreamPolicy,
}

impl<'a> PreparedTransfer<'a> {
    /// Binds one exact request and credential to an HTTPS endpoint.
    ///
    /// Uploads require nonzero declared framing, direct mode and a content type.
    /// Downloads require a full GET and transactional mode. Responses must use
    /// identity coding; no request field may override the selected credential.
    /// With Authorization, any additional credential extension (such as a
    /// signed session token) must be explicitly marked sensitive. Named
    /// credentials do not allow other credential extensions.
    pub fn new(
        expected: EndpointIdentity<'a>,
        request: TransportRequest<'a>,
        authorization: TransferAuthorization<'a>,
        policy: StreamPolicy,
    ) -> Result<Self, TransferError> {
        if expected.scheme() != EndpointScheme::Https {
            return Err(TransferError::HttpsRequired);
        }
        let fields = request.headers();
        let valid = match (policy.kind(), policy.sink_mode()) {
            (StreamKind::FiniteUpload, StreamSinkMode::Direct) => {
                !matches!(request.method(), Method::Get | Method::Head)
                    && matches!(policy.framing(), StreamFraming::Declared(n) if n != 0)
                    && fields.get("content-type").is_some()
            }
            (StreamKind::FiniteDownload, StreamSinkMode::Transactional) => {
                request.method() == Method::Get
                    && fields.get("range").is_none()
                    && fields.get("if-range").is_none()
            }
            _ => false,
        };
        if !valid || !request.body().is_empty() {
            return Err(TransferError::InvalidPolicy);
        }
        if matches!(authorization, TransferAuthorization::PresignedQuery)
            && !matches!(request.target().query(), RequestQuery::Canonical(q) if !q.as_str().is_empty())
        {
            return Err(TransferError::InvalidCredential);
        }
        validate_headers(fields, authorization)?;
        Ok(Self {
            expected,
            request,
            authorization,
            policy,
        })
    }

    /// Returns the required scheme, host, effective port and base path.
    #[must_use]
    pub const fn expected(&self) -> EndpointIdentity<'a> {
        self.expected
    }

    /// Returns the exact method, target and accompanying provider headers.
    #[must_use]
    pub const fn request(&self) -> TransportRequest<'a> {
        self.request
    }

    /// Returns the borrowed credential for trusted adapter dispatch only.
    #[must_use]
    pub const fn authorization(&self) -> TransferAuthorization<'a> {
        self.authorization
    }

    /// Returns this attempt's fixed framing and progress limits.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.policy
    }
}

impl fmt::Debug for PreparedTransfer<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedTransfer([redacted])")
    }
}

fn validate_headers(
    fields: RequestHeaders<'_>,
    authorization: TransferAuthorization<'_>,
) -> Result<(), TransferError> {
    let credential = match authorization {
        TransferAuthorization::PresignedQuery => None,
        TransferAuthorization::Authorization(value) => Some(("authorization", value)),
        TransferAuthorization::Named { name, value } => {
            if !HeaderName::new(name).is_ok_and(HeaderName::is_credential_extension)
                || value.as_str().contains([' ', ','])
            {
                return Err(TransferError::InvalidCredential);
            }
            Some((name, value))
        }
    };
    if credential.is_some_and(|(_, value)| value.as_str().is_empty()) {
        return Err(TransferError::InvalidCredential);
    }
    let encoding = fields.get("accept-encoding");
    let mut extra_fields = 0usize;
    let mut size = Some(fields.encoded_len());
    if let Some((name, value)) = credential {
        if fields.get(name).is_some() {
            return Err(TransferError::InvalidHeaders);
        }
        extra_fields = 1;
        size = size
            .and_then(|n| n.checked_add(name.len()))
            .and_then(|n| n.checked_add(value.as_str().len()))
            .and_then(|n| n.checked_add(4));
    }
    if encoding.is_none() {
        extra_fields = extra_fields.saturating_add(1);
        size = size.and_then(|n| n.checked_add("accept-encoding: identity\r\n".len()));
    }
    if fields.as_slice().len().saturating_add(extra_fields) > MAX_REQUEST_HEADERS
        || size.is_none_or(|n| n > MAX_REQUEST_HEADER_BYTES)
        || fields.as_slice().iter().any(|field| {
            field.name().as_str().contains('_')
                || (field.name().is_credential_extension()
                    && (!matches!(authorization, TransferAuthorization::Authorization(_))
                        || field.sensitivity() != HeaderSensitivity::Sensitive))
        })
        || [
            "authorization",
            "proxy-authorization",
            "cookie",
            "expect",
            "x-http-method-override",
        ]
        .iter()
        .any(|key| fields.get(key).is_some())
        || encoding.is_some_and(|field| field.value().as_str() != "identity")
    {
        return Err(TransferError::InvalidHeaders);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
