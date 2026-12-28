use super::CredentialDispatch;
use crate::credentials::AccessKeyPair;
use crate::signing::{
    self, SignedRequest, SignedStream, SigningCredentials, SigningError, StreamingVariant,
};
use cloud_sdk::authentication::{CredentialTimestamp, UnixTime};
use cloud_sdk::operation::PreparedRequest;

impl CredentialDispatch<'_, AccessKeyPair> {
    /// Signs a previously authorized exact request. Keep this dispatch
    /// alive until the response or delivery failure is classified.
    pub fn sign<'a>(
        &mut self,
        request: PreparedRequest<'a>,
        observed: CredentialTimestamp,
        utc: UnixTime,
    ) -> Result<SignedRequest<'a>, SigningError> {
        self.apply(observed, utc, |keys| signing::sign(request, keys, utc))
    }

    /// Presigns one object request, never beyond this generation's expiry.
    /// A signed URL conveys access; later local revocation cannot recall it.
    pub fn presign<'a>(
        &mut self,
        request: PreparedRequest<'a>,
        observed: CredentialTimestamp,
        utc: UnixTime,
        seconds: u32,
    ) -> Result<SignedRequest<'a>, SigningError> {
        self.apply(observed, utc, |keys| {
            signing::presign(request, keys, utc, seconds)
        })
    }

    /// Signs an explicit S3 streaming profile with the reserved generation.
    /// The caller must enforce the operation's permissions before signing.
    pub fn sign_stream<'a>(
        &mut self,
        request: PreparedRequest<'a>,
        observed: CredentialTimestamp,
        utc: UnixTime,
        variant: StreamingVariant,
        chunk_size: usize,
    ) -> Result<SignedStream<'a>, SigningError> {
        self.apply(observed, utc, |keys| {
            signing::sign_stream(request, keys, utc, variant, chunk_size)
        })
    }

    fn apply<R>(
        &mut self,
        observed: CredentialTimestamp,
        utc: UnixTime,
        action: impl FnOnce(&SigningCredentials<'_>) -> Result<R, SigningError>,
    ) -> Result<R, SigningError> {
        let scope = self.scope.authentication_scope();
        let lifetime = self.validity.lifetime;
        self.with_material(observed, |pair| {
            // The caller supplies both clocks from the same observation. Never
            // interpret a monotonic timestamp as a Unix date.
            let expires = lifetime
                .map(|validity| {
                    validity
                        .expires_at()
                        .as_seconds()
                        .checked_sub(observed.as_seconds())
                        .and_then(|remaining| utc.as_seconds().checked_add(remaining))
                        .map(UnixTime::from_seconds)
                        .ok_or(SigningError::Expiry)
                })
                .transpose()?;
            pair.with_keys(|access, secret| {
                let name = core::str::from_utf8(access).map_err(|_| SigningError::Credential)?;
                action(&SigningCredentials::new(scope, name, secret, expires)?)
            })
        })
        .map_err(|_| SigningError::Credential)?
    }
}
