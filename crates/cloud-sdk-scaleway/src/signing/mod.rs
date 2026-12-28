//! Explicit-time Signature Version 4 for prepared Scaleway S3, SQS and SNS requests.
//!
//! The caller owns credential generation, operation permits, transport identity
//! and dispatch. No clock, credential store or network is consulted. Sign only
//! after permission checks and never follow redirects using these outputs.
//!
//! ```
//! use cloud_sdk::{
//!     authentication::{AuthenticationScope, UnixTime},
//!     operation::PreparedRequest,
//! };
//! use cloud_sdk_sanitization::SecretBoxBytes;
//! use cloud_sdk_scaleway::signing::{sign, SignedRequest, SigningCredentials, SigningError};
//!
//! fn sign_attempt<'a>(
//!     request: PreparedRequest<'a>,
//!     scope: AuthenticationScope<'_>,
//!     access: &str,
//!     secret: &SecretBoxBytes,
//!     now: UnixTime,
//!     deadline: Option<UnixTime>,
//! ) -> Result<SignedRequest<'a>, SigningError> {
//!     secret.with_secret(|bytes| {
//!         let keys = SigningCredentials::new(scope, access, bytes, deadline)?;
//!         sign(request, &keys, now)
//!     })
//! }
//! ```

mod binding;
mod canonical;
mod clock;
mod crypto;
mod error;
mod headers;
mod query;
mod stream;
mod text;
mod wire;

use cloud_sdk::{Method, authentication::UnixTime, operation::PreparedRequest};
use core::fmt::Write;
use sha2::{Digest, Sha256};

use binding::{Binding, Service};
use canonical::{Chain, Input};
use clock::Window;
use headers::Headers;
use stream::Plan;
use text::Text;

pub use binding::SigningCredentials;
pub use clock::{HEADER_LIFETIME, MAX_PRESIGN_LIFETIME};
pub use error::SigningError;
pub use headers::WireHeader;
pub use stream::{SignedBody, SignedStream, StreamingVariant, sign_stream};
pub use wire::{SignedRequest, WireHead};

/// Signs all prepared headers and the exact body with an Authorization header.
///
/// S3 also receives `x-amz-content-sha256`. SQS and SNS hash the body in the
/// canonical request without adding an S3-specific header.
pub fn sign<'a>(
    prepared: PreparedRequest<'a>,
    credentials: &SigningCredentials<'_>,
    now: UnixTime,
) -> Result<SignedRequest<'a>, SigningError> {
    let binding = Binding::validate(prepared, credentials)?;
    compose(prepared, binding, credentials, now, Mode::Header).map(|(signed, _)| signed)
}

/// Presigns an S3 object GET, HEAD, or checksum-bound PUT for 1 to 604800 seconds.
///
/// PUT recipients must send the returned signed checksum header. This is not
/// an arbitrary-body upload grant. No messaging, POST policy, or STS mode.
pub fn presign<'a>(
    prepared: PreparedRequest<'a>,
    credentials: &SigningCredentials<'_>,
    now: UnixTime,
    expires_in: u32,
) -> Result<SignedRequest<'a>, SigningError> {
    let binding = Binding::validate(prepared, credentials)?;
    compose(prepared, binding, credentials, now, Mode::Query(expires_in)).map(|(signed, _)| signed)
}

#[derive(Clone, Copy)]
enum Mode {
    Header,
    Query(u32),
    Streaming(Plan),
}

fn compose<'a>(
    prepared: PreparedRequest<'a>,
    domain: Binding<'a>,
    credentials: &SigningCredentials<'_>,
    now: UnixTime,
    mode: Mode,
) -> Result<(SignedRequest<'a>, Chain), SigningError> {
    let presign = match mode {
        Mode::Query(ttl) => Some(ttl),
        _ => None,
    };
    let window = Window::new(now, presign, credentials.expires)?;
    let request = prepared.transport_request();
    let mut headers = Headers::new(request.headers(), domain.endpoint.host())?;
    if presign.is_none() {
        let mut timestamp = Text::new(16)?;
        timestamp.write_str(window.timestamp())?;
        headers.generate("x-amz-date", timestamp)?;
    }
    let body = request.body();
    let hash;
    let payload = match mode {
        Mode::Header => {
            hash = crypto::sha256(body)?;
            if domain.service == Service::S3 {
                let mut value = Text::new(crypto::HEX_BYTES)?;
                value.write_str(hash.as_str())?;
                headers.generate("x-amz-content-sha256", value)?;
            }
            hash.as_str()
        }
        Mode::Query(_) => {
            domain.require_object(request)?;
            match request.method() {
                Method::Get | Method::Head => {}
                Method::Put => {
                    headers.generate(
                        "x-amz-checksum-sha256",
                        crypto::digest(Sha256::new_with_prefix(body), true)?,
                    )?;
                }
                _ => return Err(SigningError::Unsupported),
            }
            "UNSIGNED-PAYLOAD"
        }
        Mode::Streaming(plan) => {
            domain.require_object(request)?;
            if request.method() != Method::Put {
                return Err(SigningError::Unsupported);
            }
            plan.add_headers(&mut headers)?
        }
    };
    let input = Input {
        domain,
        request,
        window: &window,
        access: credentials.access.as_str(),
    };
    let (chain, presigned) = input.sign(credentials.secret, &mut headers, payload, presign)?;
    let signed = SignedRequest {
        prepared,
        endpoint: domain.endpoint,
        window,
        headers,
        presigned,
    };
    Ok((signed, chain))
}

#[cfg(test)]
mod tests;
