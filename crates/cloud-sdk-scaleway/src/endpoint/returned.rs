use cloud_sdk::transport::{
    EndpointIdentity, EndpointScheme, MAX_ENDPOINT_HOST_BYTES, MAX_REQUEST_TARGET_BYTES,
    RequestTarget,
};
use core::fmt;

use super::{BoundTarget, Destination, EndpointError, dns_name};

/// Comparison-only, untrusted HTTPS URL from a response.
///
/// No accessors, conversion to a destination, redirect, credential lookup or
/// automatic retrieval. The caller retains ownership of any sensitive input.
/// Userinfo, fragments, explicit default ports and noncanonical spellings
/// are not normalized. Unsupported links should remain opaque response data.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::endpoint::{Destination, ReturnedUrl};
/// fn as_origin(link: ReturnedUrl<'_>) -> Destination<'_> { link.into() }
/// ```
pub struct ReturnedUrl<'a> {
    identity: EndpointIdentity<'a>,
    target: Option<RequestTarget<'a>>,
}

impl<'a> ReturnedUrl<'a> {
    /// Bounds the entire input before parsing the narrow comparison grammar.
    pub fn new(value: &'a str) -> Result<Self, EndpointError> {
        use EndpointError::ReturnedUrlMismatch as Invalid;
        const MAX_URL: usize =
            "https://".len() + MAX_ENDPOINT_HOST_BYTES + ":65535".len() + MAX_REQUEST_TARGET_BYTES;
        if value.len() > MAX_URL {
            return Err(Invalid);
        }
        let value = value.strip_prefix("https://").ok_or(Invalid)?;
        let (authority, target) = match value.find('/') {
            Some(start) => {
                let (authority, tail) = value.split_at(start);
                (
                    authority,
                    Some(RequestTarget::new(tail).map_err(|_| Invalid)?),
                )
            }
            None => (value, None),
        };
        let (host, port) = match authority.split_once(':') {
            Some((host, digits)) => {
                if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Invalid);
                }
                let port = digits.parse::<u16>().map_err(|_| Invalid)?;
                if port == 443 {
                    return Err(Invalid);
                }
                (host, port)
            }
            None => (authority, 443),
        };
        let identity =
            EndpointIdentity::new(EndpointScheme::Https, host, port, "/").map_err(|_| Invalid)?;
        if !dns_name(host) {
            return Err(Invalid);
        }
        Ok(Self { identity, target })
    }

    /// Compares a discovered base to an independently selected destination.
    /// No path except an optional root slash is admitted.
    pub fn verify_base(&self, expected: Destination<'_>) -> Result<(), EndpointError> {
        if self.identity == expected.identity()
            && self.target.is_none_or(|target| target.as_str() == "/")
        {
            Ok(())
        } else {
            Err(EndpointError::ReturnedUrlMismatch)
        }
    }

    /// Compares the exact origin, path and query bytes in order, preserving
    /// absent versus empty query and requiring an explicit path. Even on
    /// success only the independent expectation is usable for requests.
    pub fn verify_target(&self, expected: BoundTarget<'_>) -> Result<(), EndpointError> {
        if self.identity == expected.destination().identity()
            && self
                .target
                .is_some_and(|target| target.as_str() == expected.target().as_str())
        {
            Ok(())
        } else {
            Err(EndpointError::ReturnedUrlMismatch)
        }
    }
}

impl fmt::Debug for ReturnedUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReturnedUrl([redacted])")
    }
}
