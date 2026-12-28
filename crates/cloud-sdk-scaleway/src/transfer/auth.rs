use super::DataError;
#[cfg(feature = "sigv4")]
use crate::{credentials::AccessKeyPair, signing::StreamingVariant};
use crate::{
    credentials::{BearerToken, CredentialSnapshot, ProductToken},
    endpoint::Audience,
};
use cloud_sdk::Method;
#[cfg(feature = "sigv4")]
use cloud_sdk::authentication::UnixTime;
use core::fmt;

/// One explicit encoding of a Cockpit product token. No fallback is attempted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CockpitAuth {
    /// The unprefixed X-Token header.
    Token,
    /// Authorization with a Bearer scheme.
    Bearer,
    /// Authorization with a fixed non-secret username and the token as password.
    Basic,
}

/// The selected data-plane credential family, not a credential discovery policy.
///
/// The snapshot must be admitted against a trusted, independently configured
/// destination. No control-plane credential can be supplied here.
pub struct TransferAuth<'a>(pub(super) Family<'a>);

pub(super) enum Family<'a> {
    Generative(&'a CredentialSnapshot<'a, BearerToken>),
    RegistryBearer(&'a CredentialSnapshot<'a, BearerToken>),
    RegistryBasic(&'a CredentialSnapshot<'a, ProductToken>),
    Cockpit(&'a CredentialSnapshot<'a, ProductToken>, CockpitAuth),
    #[cfg(feature = "sigv4")]
    Signed {
        snapshot: &'a CredentialSnapshot<'a, AccessKeyPair>,
        utc: UnixTime,
        chunks: Option<(StreamingVariant, usize)>,
    },
}

impl<'a> TransferAuth<'a> {
    /// A serverless Generative API token, bound to the selected project mode.
    #[must_use]
    pub const fn generative(token: &'a CredentialSnapshot<'a, BearerToken>) -> Self {
        Self(Family::Generative(token))
    }

    /// An issued distribution token. The registry product must first check
    /// token issuer, service, repository, granted actions and expiry.
    #[must_use]
    pub const fn registry_bearer(token: &'a CredentialSnapshot<'a, BearerToken>) -> Self {
        Self(Family::RegistryBearer(token))
    }

    /// A separately admitted registry login secret with username `nologin`.
    /// Never select this as a fallback after a rejected bearer or a redirect.
    #[must_use]
    pub const fn registry_basic(password: &'a CredentialSnapshot<'a, ProductToken>) -> Self {
        Self(Family::RegistryBasic(password))
    }

    /// A data-source-specific Cockpit token in exactly the requested encoding.
    #[must_use]
    pub const fn cockpit(
        token: &'a CredentialSnapshot<'a, ProductToken>,
        mode: CockpitAuth,
    ) -> Self {
        Self(Family::Cockpit(token, mode))
    }

    /// Header-sign the exact immutable prepared body. Supply UTC from the
    /// same observation as the dispatch's monotonic credential timestamp.
    #[cfg(feature = "sigv4")]
    #[must_use]
    pub const fn sigv4(snapshot: &'a CredentialSnapshot<'a, AccessKeyPair>, utc: UnixTime) -> Self {
        Self(Family::Signed {
            snapshot,
            utc,
            chunks: None,
        })
    }

    /// Explicit S3 aws-chunked PUT profile, never a fallback or default.
    /// Declare the decoded length. The byte ceiling must also admit the exact
    /// encoded length including the terminal frame and any signed trailer.
    #[cfg(feature = "sigv4")]
    #[must_use]
    pub const fn sigv4_stream(
        snapshot: &'a CredentialSnapshot<'a, AccessKeyPair>,
        utc: UnixTime,
        variant: StreamingVariant,
        chunk_size: usize,
    ) -> Self {
        Self(Family::Signed {
            snapshot,
            utc,
            chunks: Some((variant, chunk_size)),
        })
    }

    pub(super) fn check(&self, audience: Audience, method: Method) -> Result<(), DataError> {
        match (&self.0, audience, method) {
            (Family::Generative(_), Audience::Generative, Method::Get | Method::Post)
            | (Family::RegistryBearer(_) | Family::RegistryBasic(_), Audience::Registry, _)
            | (Family::Cockpit(..), Audience::Cockpit(_), Method::Get | Method::Post) => Ok(()),
            // Buffered C13-approved administration only. The finite stream
            // direction check still rejects bodyless DELETE.
            #[cfg(feature = "cockpit")]
            (Family::Cockpit(_, CockpitAuth::Bearer), Audience::Cockpit(_), Method::Delete) => {
                Ok(())
            }
            #[cfg(feature = "sigv4")]
            (Family::Signed { .. }, Audience::S3, Method::Put)
            | (
                Family::Signed { chunks: None, .. },
                Audience::S3 | Audience::Sqs | Audience::Sns,
                Method::Get | Method::Post,
            ) => Ok(()),
            _ => Err(DataError::Family),
        }
    }

    pub(super) const fn is_signed(&self) -> bool {
        match self.0 {
            #[cfg(feature = "sigv4")]
            Family::Signed { .. } => true,
            _ => false,
        }
    }
}

impl fmt::Debug for TransferAuth<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("TransferAuth([redacted])")
    }
}
