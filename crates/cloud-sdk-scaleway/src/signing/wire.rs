use cloud_sdk::{
    Method,
    authentication::UnixTime,
    operation::PreparedRequest,
    transport::{EndpointIdentity, RequestTarget},
};
use core::fmt::{self, Write};

use super::{SigningError, WireHeader, clock::Window, headers::Headers, text::Text};

/// Immutable prepared operation plus its cleanup-owned authorization data.
///
/// No dispatch or permit is implied. Send the exact bytes from [Self::open]
/// without redirect, host/target normalization, or header substitution.
pub struct SignedRequest<'a> {
    pub(super) prepared: PreparedRequest<'a>,
    pub(super) endpoint: EndpointIdentity<'a>,
    pub(super) window: Window,
    pub(super) headers: Headers<'a>,
    pub(super) presigned: Option<Text>,
}

impl<'a> SignedRequest<'a> {
    /// Original prepared operation and policy, before adding authentication.
    #[must_use]
    pub const fn prepared(&self) -> PreparedRequest<'a> {
        self.prepared
    }

    /// Exclusive local deadline, capped by any supplied credential expiry.
    #[must_use]
    pub const fn expires_at(&self) -> UnixTime {
        self.window.expires
    }

    /// Checks the transport endpoint and UTC window before exposing wire bytes.
    pub fn open(
        &self,
        endpoint: EndpointIdentity<'_>,
        now: UnixTime,
    ) -> Result<(WireHead<'_>, &[u8]), SigningError> {
        let head = self.head(endpoint, now)?;
        Ok((head, self.prepared.transport_request().body()))
    }

    pub(super) fn head(
        &self,
        endpoint: EndpointIdentity<'_>,
        now: UnixTime,
    ) -> Result<WireHead<'_>, SigningError> {
        if endpoint != self.endpoint {
            return Err(SigningError::Scope);
        }
        self.window.check(now)?;
        let request = self.prepared.transport_request();
        let target = match &self.presigned {
            Some(target) => RequestTarget::new(target.as_str()).map_err(|_| SigningError::Query)?,
            None => request.target(),
        };
        Ok(WireHead {
            endpoint: self.endpoint,
            method: request.method(),
            target,
            headers: self.headers.entries(),
        })
    }

    /// Temporarily exposes an HTTPS sharing URL for a presigned operation.
    ///
    /// The URL is a bearer capability. Any extra signed headers from
    /// [Self::open] (including a PUT checksum) are also required by the recipient.
    pub fn with_presigned_url<T>(
        &self,
        now: UnixTime,
        use_url: impl FnOnce(&str) -> T,
    ) -> Result<T, SigningError> {
        let target = self.presigned.as_ref().ok_or(SigningError::Unsupported)?;
        self.window.check(now)?;
        let len = self
            .endpoint
            .host()
            .len()
            .saturating_add(target.as_str().len())
            .saturating_add(8);
        let mut url = Text::new(len)?;
        write!(url, "https://{}{}", self.endpoint.host(), target.as_str())?;
        Ok(use_url(url.as_str()))
    }
}

impl fmt::Debug for SignedRequest<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignedRequest([redacted])")
    }
}

/// Checked wire head borrowed from a signed request. Treat the target as sensitive.
pub struct WireHead<'a> {
    endpoint: EndpointIdentity<'a>,
    method: Method,
    target: RequestTarget<'a>,
    headers: &'a [WireHeader<'a>],
}

impl<'a> WireHead<'a> {
    /// Returns the only origin for which these headers were generated.
    #[must_use]
    pub const fn endpoint(&self) -> EndpointIdentity<'a> {
        self.endpoint
    }

    /// Returns the signed HTTP method.
    #[must_use]
    pub const fn method(&self) -> Method {
        self.method
    }

    /// Returns the exact origin-form target, including presigned parameters.
    #[must_use]
    pub const fn target(&self) -> RequestTarget<'a> {
        self.target
    }

    /// All original and generated fields, including Host (or HTTP/2 authority).
    #[must_use]
    pub const fn headers(&self) -> &'a [WireHeader<'a>] {
        self.headers
    }
}

impl fmt::Debug for WireHead<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WireHead([redacted])")
    }
}
