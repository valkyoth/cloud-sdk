use cloud_sdk::{
    authentication::{
        AuthenticationScope, AuthenticationScopePolicy, CredentialTimestamp, MAX_SCOPE_VALUE_BYTES,
    },
    transport::{
        DeliveryClassified, DeliveryPhase, HeaderValue, MAX_HEADER_VALUE_BYTES, StatusCode,
    },
};
use cloud_sdk_sanitization::SecretBuffer;
use core::fmt;

use crate::{
    credentials::{BearerToken, CredentialDispatch, CredentialSnapshot, ProductToken},
    transfer::{CockpitAuth, encode_login},
};

use super::{Error, Operation, Repository};

type Clock<'a> = &'a (dyn Fn() -> CredentialTimestamp + Sync);

enum Source<'a> {
    Anonymous,
    Staged(AuthenticationScope<'a>, SecretBuffer<'a>),
    Basic(
        Repository<'a>,
        Operation,
        &'a CredentialSnapshot<'a, ProductToken>,
        Clock<'a>,
    ),
    Bearer(
        Repository<'a>,
        Operation,
        &'a CredentialSnapshot<'a, BearerToken>,
        Clock<'a>,
    ),
}

/// Exactly one explicit attempt. No credentials are loaded, minted or refreshed.
pub struct Access<'a>(Source<'a>);

impl<'a> Access<'a> {
    /// Dispatch without an Authorization field, including for public pulls.
    #[must_use]
    pub const fn anonymous() -> Self {
        Self(Source::Anonymous)
    }

    /// Use a protected Registry password for exactly `repository` and `operation`.
    /// The SDK supplies the fixed `nologin` username and encodes the field.
    /// Choose the allowed repository independently from trusted configuration.
    /// Supply the same trusted time base used when admitting the credential;
    /// the callback runs during dispatch, not at future construction.
    #[must_use]
    pub const fn basic(
        repository: Repository<'a>,
        operation: Operation,
        token: &'a CredentialSnapshot<'a, ProductToken>,
        clock: Clock<'a>,
    ) -> Self {
        Self(Source::Basic(repository, operation, token, clock))
    }

    /// Use a Registry bearer token without a scheme prefix. Select a token
    /// granted to this repository and action independently of any challenge.
    /// Supply the same trusted time base used when admitting the credential.
    #[must_use]
    pub const fn bearer(
        repository: Repository<'a>,
        operation: Operation,
        token: &'a CredentialSnapshot<'a, BearerToken>,
        clock: Clock<'a>,
    ) -> Self {
        Self(Source::Bearer(repository, operation, token, clock))
    }

    /// Take an already encoded registry login from a trusted credential
    /// adapter for this attempt only. The adapter owns expiry, rotation, scope
    /// at ingestion and the original secret. Never derive the supplied scope
    /// from a received URL, challenge or pending request. The staging buffer
    /// is wiped on drop, including cancellation before the first poll.
    #[must_use]
    pub const fn staged(scope: AuthenticationScope<'a>, field: SecretBuffer<'a>) -> Self {
        Self(Source::Staged(scope, field))
    }

    pub(super) fn dispatch<R, E: DeliveryClassified>(
        self,
        send: impl FnOnce(&mut Attempt<'_, '_>) -> Result<R, E>,
    ) -> Result<R, E> {
        let mut bytes = [0; MAX_HEADER_VALUE_BYTES];
        let mut attempt = self.attempt(&mut bytes);
        let result = send(&mut attempt);
        attempt.finish(result)
    }

    pub(super) fn attempt(self, bytes: &mut [u8; MAX_HEADER_VALUE_BYTES]) -> Attempt<'a, '_> {
        Attempt {
            source: self.0,
            active: None,
            scratch: SecretBuffer::new(bytes),
        }
    }
}

impl fmt::Debug for Access<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Access([redacted])")
    }
}

enum Lease<'a> {
    Basic(CredentialDispatch<'a, ProductToken>),
    Bearer(CredentialDispatch<'a, BearerToken>),
}

pub(super) struct Attempt<'a, 's> {
    source: Source<'a>,
    active: Option<Lease<'a>>,
    scratch: SecretBuffer<'s>,
}

impl Attempt<'_, '_> {
    pub(super) fn resolve(
        &mut self,
        repo: Repository<'_>,
        operation: Operation,
        policy: AuthenticationScopePolicy<'_>,
    ) -> Result<Option<HeaderValue<'_>>, Error> {
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let binding = repo
            .destination()
            .authentication(&mut audience)
            .map_err(|_| Error::Binding)?;
        policy
            .validate(binding.scope())
            .map_err(|_| Error::Binding)?;
        let scope = binding.credential_scope().map_err(|_| Error::Binding)?;
        macro_rules! encode {
            ($allowed:ident, $operation:ident, $snapshot:ident, $clock:ident, $mode:ident) => {{
                if *$allowed != repo || *$operation != operation || self.active.is_some() {
                    return Err(Error::Binding);
                }
                let now = $clock();
                let mut dispatch = $snapshot
                    .reserve_dispatch(scope, now)
                    .map_err(|_| Error::Binding)?;
                let written = dispatch.with_material(now, |token| {
                    token.with_token(|bytes| {
                        encode_login(CockpitAuth::$mode, bytes, self.scratch.as_mut_slice())
                    })
                });
                self.active = Some(Lease::$mode(dispatch));
                written
                    .map_err(|_| Error::Binding)?
                    .map_err(|_| Error::Binding)?
            }};
        }
        let length = match &self.source {
            Source::Anonymous => return Ok(None),
            Source::Staged(assigned, value) => {
                policy.validate(*assigned).map_err(|_| Error::Binding)?;
                return checked(value.as_slice()).map(Some);
            }
            Source::Basic(allowed, intended, token, clock) => {
                encode!(allowed, intended, token, clock, Basic)
            }
            Source::Bearer(allowed, intended, token, clock) => {
                encode!(allowed, intended, token, clock, Bearer)
            }
        };
        let field = self
            .scratch
            .as_slice()
            .get(..length)
            .ok_or(Error::Binding)?;
        checked(field).map(Some)
    }

    // Cancellation, unwind, an unclassified delivery or an authentication
    // rejection drops the active guard without accepting this generation.
    pub(super) fn finish<R, E: DeliveryClassified>(self, result: Result<R, E>) -> Result<R, E> {
        let release = match &result {
            Ok(_) => true,
            Err(error) if error.delivery_phase() == DeliveryPhase::NotSent => true,
            Err(error) => matches!(error.observed_status().map(StatusCode::get),
                Some(status) if status >= 200 && !matches!(status, 401 | 403)),
        };
        if release {
            match self.active {
                Some(Lease::Basic(active)) => active.complete(),
                Some(Lease::Bearer(active)) => active.complete(),
                None => {}
            }
        }
        result
    }
}

fn checked(field: &[u8]) -> Result<HeaderValue<'_>, Error> {
    let value = core::str::from_utf8(field).map_err(|_| Error::Binding)?;
    let header = HeaderValue::new(value).map_err(|_| Error::Binding)?;
    if let Some(basic) = value.strip_prefix("Basic ") {
        let mut storage = [0; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
        let mut decoded = SecretBuffer::new(&mut storage);
        let n = base64_ng::STANDARD
            .decode_slice(basic.as_bytes(), decoded.as_mut_slice())
            .map_err(|_| Error::Binding)?;
        let password = decoded
            .as_slice()
            .get(..n)
            .and_then(|bytes| bytes.strip_prefix(b"nologin:"))
            .ok_or(Error::Binding)?;
        if password.is_empty() || !password.iter().all(u8::is_ascii_graphic) {
            return Err(Error::Binding);
        }
        return Ok(header);
    }
    let token = value.strip_prefix("Bearer ").ok_or(Error::Binding)?;
    let unpadded = token.trim_end_matches('=');
    if unpadded.is_empty()
        || !unpadded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
    {
        return Err(Error::Binding);
    }
    Ok(header)
}

// Rust's AsyncFnOnce does not yet express that its returned future is
// Send. Keep the borrow and the result classification together in all
// async paths, without boxing futures or exposing a credential field.
macro_rules! dispatch_async {
    ($access:ident, |$login:ident| $body:block) => {{
        let mut bytes = [0; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
        let mut active = $access.attempt(&mut bytes);
        let $login = &mut active;
        let result = async $body.await;
        active.finish(result)
    }};
}

pub(super) use dispatch_async;
