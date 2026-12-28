use cloud_sdk::authentication::MAX_SIGNING_KEY_ID_BYTES;
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};
use core::fmt;

use super::CredentialError;

/// Local byte limit for an unprefixed token, before any adapter-specific limit.
pub const MAX_TOKEN_BYTES: usize = 4096;
/// Local byte limit for the secret half of an access key pair.
pub const MAX_SECRET_KEY_BYTES: usize = 4096;
/// Local byte limit for a single one-time credential output, not a bulk payload.
pub const MAX_ONE_TIME_SECRET_BYTES: usize = 65_536;

mod sealed {
    pub trait Sealed {}
}

/// Closed set of non-cloneable Scaleway authentication materials.
///
/// The concrete type fixes the intended wire family. There is no conversion
/// between token families, nor a public byte, string or serialization interface.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::credentials::{BearerToken, Credentials, XAuthToken};
/// fn control(_: &Credentials<'_, XAuthToken>) {}
/// fn wrong(c: &Credentials<'_, BearerToken>) { control(c); }
/// ```
pub trait CredentialMaterial: sealed::Sealed {}

macro_rules! redacted {
    ($name:ident) => {
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        }
    };
}

macro_rules! token {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        pub struct $name(SecretBoxBytes);

        impl $name {
            /// Protects an unprefixed token and clears the whole input, even on failure.
            pub fn from_mut_bytes(source: &mut [u8]) -> Result<Self, CredentialError> {
                Self::from_secret_buffer(SecretBuffer::new(source))
            }

            /// Consumes a guarded input and clears it before returning.
            pub fn from_secret_buffer(source: SecretBuffer<'_>) -> Result<Self, CredentialError> {
                Self::from_protected(protect(source.as_slice(), MAX_TOKEN_BYTES)?)
            }

            /// Validates and moves protected storage without another byte copy.
            pub fn from_protected(bytes: SecretBoxBytes) -> Result<Self, CredentialError> {
                let token = Self(bytes);
                token.with_token(validate_token)?;
                Ok(token)
            }

            pub(crate) fn with_token<R>(&self, apply: impl FnOnce(&[u8]) -> R) -> R {
                self.0.with_secret(apply)
            }
        }

        impl sealed::Sealed for $name {}
        impl CredentialMaterial for $name {}
        redacted!($name);
    };
}

token!(
    XAuthToken,
    "Raw X-Auth-Token value, without a header name or prefix."
);
token!(
    BearerToken,
    "Bearer token, without the Authorization scheme prefix."
);
token!(
    ProductToken,
    "Product-issued token, bound separately to its product and audience."
);

/// A protected signing identity and secret, always installed and retired together.
///
/// Both values are treated as sensitive. The identifier must fit the neutral
/// signing key limit and cannot contain credential-scope separators.
pub struct AccessKeyPair {
    access: SecretBoxBytes,
    secret: SecretBoxBytes,
}

impl AccessKeyPair {
    /// Protects both inputs and clears both complete slices, even on failure.
    pub fn from_mut_bytes(access: &mut [u8], secret: &mut [u8]) -> Result<Self, CredentialError> {
        Self::from_secret_buffers(SecretBuffer::new(access), SecretBuffer::new(secret))
    }

    /// Consumes two guards before validating or allocating either value.
    pub fn from_secret_buffers(
        access: SecretBuffer<'_>,
        secret: SecretBuffer<'_>,
    ) -> Result<Self, CredentialError> {
        Self::from_protected(
            protect(access.as_slice(), MAX_SIGNING_KEY_ID_BYTES)?,
            protect(secret.as_slice(), MAX_SECRET_KEY_BYTES)?,
        )
    }

    /// Takes two already protected values without copying either allocation.
    pub fn from_protected(
        access: SecretBoxBytes,
        secret: SecretBoxBytes,
    ) -> Result<Self, CredentialError> {
        let pair = Self { access, secret };
        pair.with_keys(|access, secret| {
            check_length(access.len(), MAX_SIGNING_KEY_ID_BYTES)?;
            check_length(secret.len(), MAX_SECRET_KEY_BYTES)?;
            if !access
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(b))
                || !secret.iter().all(u8::is_ascii_graphic)
            {
                return Err(CredentialError::InvalidByte);
            }
            Ok(())
        })?;
        Ok(pair)
    }

    pub(crate) fn with_keys<R>(&self, apply: impl FnOnce(&[u8], &[u8]) -> R) -> R {
        self.access
            .with_secret(|access| self.secret.with_secret(|secret| apply(access, secret)))
    }
}

impl sealed::Sealed for AccessKeyPair {}
impl CredentialMaterial for AccessKeyPair {}
redacted!(AccessKeyPair);

/// One protected, possibly binary, output from an issuance operation.
///
/// The receiver takes ownership of the protected allocation exactly once.
/// Dropping an unclaimed output clears it. Neither this type nor delivery
/// can prevent a trusted recipient from making its own copies.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::credentials::OneTimeSecret;
/// fn twice(output: OneTimeSecret) {
///     output.deliver(drop);
///     output.deliver(drop);
/// }
/// ```
#[must_use]
pub struct OneTimeSecret(SecretBoxBytes);

impl OneTimeSecret {
    /// Moves a copy into protected storage and clears the complete source slice.
    pub fn from_mut_bytes(source: &mut [u8]) -> Result<Self, CredentialError> {
        Self::from_secret_buffer(SecretBuffer::new(source))
    }

    /// Consumes a guarded issuance response field and clears its source.
    pub fn from_secret_buffer(source: SecretBuffer<'_>) -> Result<Self, CredentialError> {
        protect(source.as_slice(), MAX_ONE_TIME_SECRET_BYTES).map(Self)
    }

    /// Takes an already protected response field without copying it.
    pub fn from_protected(bytes: SecretBoxBytes) -> Result<Self, CredentialError> {
        check_length(bytes.len(), MAX_ONE_TIME_SECRET_BYTES)?;
        Ok(Self(bytes))
    }

    /// Transfers the protected allocation to a credential constructor or secret store.
    pub fn deliver<R>(self, receive: impl FnOnce(SecretBoxBytes) -> R) -> R {
        receive(self.0)
    }
}

redacted!(OneTimeSecret);

fn check_length(len: usize, maximum: usize) -> Result<(), CredentialError> {
    if len == 0 {
        Err(CredentialError::Empty)
    } else if len > maximum {
        Err(CredentialError::TooLong)
    } else {
        Ok(())
    }
}

fn protect(bytes: &[u8], maximum: usize) -> Result<SecretBoxBytes, CredentialError> {
    check_length(bytes.len(), maximum)?;
    SecretBoxBytes::try_from_slice(bytes, maximum).map_err(|_| CredentialError::Allocation)
}

fn validate_token(bytes: &[u8]) -> Result<(), CredentialError> {
    check_length(bytes.len(), MAX_TOKEN_BYTES)?;
    // RFC 6750 b64token for bearer; the same conservative local character
    // profile for raw header tokens. No whitespace, schemes or embedded padding.
    let mut padding = false;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'=' && index != 0 {
            padding = true;
        } else if padding || !(byte.is_ascii_alphanumeric() || b"-._~+/".contains(byte)) {
            return Err(CredentialError::InvalidByte);
        }
    }
    Ok(())
}
