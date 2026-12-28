use super::*;
use crate::credentials::OneTimeSecret;
use cloud_sdk_sanitization::SecretBoxBytes;

/// A successful HTTP exchange does not imply a positive verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Verification {
    /// The provider explicitly returned true.
    Valid,
    /// The provider explicitly returned false. Reject the signature.
    Invalid,
}

/// Data-key result. Persist only the encrypted form.
#[must_use]
pub struct DataKey {
    /// Ciphertext to keep with the original wrapping key identity.
    pub ciphertext: SecretBoxBytes,
    /// Only present after explicit plaintext release approval.
    pub plaintext: Option<OneTimeSecret>,
}

/// Both outputs of one decrypt. Never silently replace stored ciphertext.
#[must_use]
pub struct Decryption {
    /// Ephemeral plaintext.
    pub plaintext: OneTimeSecret,
    /// Optional provider re-encryption under the latest rotation.
    pub rotated_ciphertext: Option<SecretBoxBytes>,
}

fn identity(value: Observed<'_>, key: ResourceId<'_>) -> Result<()> {
    scope(value.inspect(|actual| actual == key.as_str())?)
}

impl ControlResponse<k::Verify> {
    /// Consume the response. Authorize subsequent use only on an explicit
    /// `Ok(Verification::Valid)`, never merely on a successful HTTP status.
    pub fn into_verification(self, key: ResourceId<'_>) -> Result<Verification> {
        let view = self.data()?;
        identity(view.get(k::VerifyResponse::KEY_ID)?.required()?, key)?;
        Ok(if view.get(k::VerifyResponse::VALID)?.required()? {
            Verification::Valid
        } else {
            Verification::Invalid
        })
    }
}

impl ControlResponse<k::GenerateDataKey> {
    /// Consume the result, checking the intended wrapping key and release
    /// policy again before decoding into clearing storage.
    pub fn into_data_key(self, key: ResourceId<'_>, release: Release) -> Result<DataKey> {
        let view = self.data()?;
        identity(view.get(k::DataKey::KEY_ID)?.required()?, key)?;
        let plaintext = match (release, view.get(k::DataKey::PLAINTEXT)?) {
            (Release::WithPlaintext, Presence::Value(v)) => Some(protected::once(v, 32)?),
            (Release::CiphertextOnly, Presence::Absent | Presence::Null) => None,
            _ => return Err(ContractError::Intent),
        };
        let ciphertext =
            protected::take(view.get(k::DataKey::CIPHERTEXT)?.required()?, CIPHERTEXT)?;
        Ok(DataKey {
            ciphertext,
            plaintext,
        })
    }
}

impl ControlResponse<k::Decrypt> {
    /// Consume both the plaintext and any returned rotated ciphertext.
    pub fn into_decryption(self, key: ResourceId<'_>) -> Result<Decryption> {
        let view = self.data()?;
        identity(view.get(k::DecryptResponse::KEY_ID)?.required()?, key)?;
        let rotated_ciphertext = match view.get(k::DecryptResponse::CIPHERTEXT)? {
            Presence::Value(v) => Some(protected::take(v, CIPHERTEXT)?),
            Presence::Absent | Presence::Null => None,
        };
        let plaintext = protected::once(
            view.get(k::DecryptResponse::PLAINTEXT)?.required()?,
            PLAINTEXT,
        )?;
        Ok(Decryption {
            plaintext,
            rotated_ciphertext,
        })
    }
}

impl ControlResponse<k::UnwrapKey> {
    /// Consume the unwrapped plaintext into the one-time delivery model.
    pub fn into_unwrapped_key(self, key: ResourceId<'_>) -> Result<OneTimeSecret> {
        let view = self.data()?;
        identity(view.get(k::UnwrapKeyResponse::KEY_ID)?.required()?, key)?;
        protected::once(
            view.get(k::UnwrapKeyResponse::PLAINTEXT)?.required()?,
            UNWRAPPED,
        )
    }
}

macro_rules! take {
    ($operation:ty,$method:ident,$model:ty,$field:ident,$max:expr) => {
        impl ControlResponse<$operation> {
            /// Consume this checked response and decode its exact binary
            /// result into protected storage after rechecking the key ID.
            pub fn $method(self, key: ResourceId<'_>) -> Result<SecretBoxBytes> {
                let view = self.data()?;
                identity(view.get(<$model>::KEY_ID)?.required()?, key)?;
                protected::take(view.get(<$model>::$field)?.required()?, $max)
            }
        }
    };
}

take!(
    k::Encrypt,
    into_ciphertext,
    k::EncryptResponse,
    CIPHERTEXT,
    CIPHERTEXT
);
take!(
    k::WrapKey,
    into_ciphertext,
    k::WrapKeyResponse,
    CIPHERTEXT,
    WRAPPED
);
take!(
    k::Sign,
    into_signature,
    k::SignResponse,
    SIGNATURE,
    SIGNATURE
);
