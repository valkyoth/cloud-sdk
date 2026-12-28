use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};
use core::fmt::Write;
use hmac::{Hmac, KeyInit, Mac, digest::FixedOutput};
use sha2::{Digest, Sha256};

use super::{SigningError, binding::MAX_SECRET_BYTES, text::Text};

const SHA256_BYTES: usize = 32;
pub(super) const HEX_BYTES: usize = 64;
type HmacSha256 = Hmac<Sha256>;

pub(super) fn sha256(bytes: &[u8]) -> Result<Text, SigningError> {
    digest(Sha256::new_with_prefix(bytes), false)
}

pub(super) fn digest(hash: Sha256, base64: bool) -> Result<Text, SigningError> {
    let mut digest = [0; SHA256_BYTES];
    let mut scratch = SecretBuffer::new(&mut digest);
    let output = scratch
        .as_mut_slice()
        .try_into()
        .map_err(|_| SigningError::Encoding)?;
    Digest::finalize_into(hash, output);
    if !base64 {
        let mut result = Text::new(HEX_BYTES)?;
        result.hex(scratch.as_slice())?;
        return Ok(result);
    }
    let mut encoded = [0; 44];
    let mut encoded = SecretBuffer::new(&mut encoded);
    let len = base64_ng::STANDARD
        .encode_slice(scratch.as_slice(), encoded.as_mut_slice())
        .map_err(|_| SigningError::Encoding)?;
    let value = encoded
        .as_slice()
        .get(..len)
        .ok_or(SigningError::Encoding)?;
    let mut result = Text::new(44)?;
    result.write_str(core::str::from_utf8(value).map_err(|_| SigningError::Encoding)?)?;
    Ok(result)
}

// Always finalize directly into guarded storage, including the intermediate keys.
fn mac(key: &[u8], message: &[u8]) -> Result<HmacSha256, SigningError> {
    let mut signer = HmacSha256::new_from_slice(key).map_err(|_| SigningError::Credential)?;
    Mac::update(&mut signer, message);
    Ok(signer)
}

fn finish(signer: HmacSha256, output: &mut [u8]) -> Result<(), SigningError> {
    let slot = output.try_into().map_err(|_| SigningError::Encoding)?;
    FixedOutput::finalize_into(signer, slot);
    Ok(())
}

#[cfg(test)]
#[test]
fn guarded_key_storage_and_early_failure_cleanup() -> Result<(), SigningError> {
    let mut key = SigningKey::derive(b"fixture-only", "20130524", "fr-par", "s3")?;
    assert!(core::mem::needs_drop::<SigningKey>());
    assert!(key.0.with_secret(|slot| slot.iter().any(|b| *b != 0)));
    key.0.clear_secret();
    assert!(key.0.with_secret(|slot| slot.iter().all(|b| *b == 0)));

    for len in [SHA256_BYTES, SHA256_BYTES - 1] {
        let mut bytes = [0x55; SHA256_BYTES];
        {
            let mut slot = SecretBuffer::new(&mut bytes);
            let out = slot.as_mut_slice().split_at_mut(len).0;
            let result = derive_into(b"test", "20130524", "nl-ams", "sqs", out);
            if len == SHA256_BYTES {
                assert!(result.is_ok());
            } else {
                assert_eq!(result, Err(SigningError::Encoding));
            }
        }
        assert_eq!(bytes, [0; SHA256_BYTES]);
    }
    Ok(())
}

pub(super) struct SigningKey(SecretBoxBytes);

impl SigningKey {
    pub(super) fn derive(
        secret: &[u8],
        date: &str,
        region: &str,
        service: &str,
    ) -> Result<Self, SigningError> {
        let mut key = SecretBoxBytes::try_zeroed(SHA256_BYTES, SHA256_BYTES)
            .map_err(|_| SigningError::Allocation)?;
        key.with_secret_mut(|slot| derive_into(secret, date, region, service, slot))?;
        Ok(Self(key))
    }

    pub(super) fn sign(&self, message: &str) -> Result<Text, SigningError> {
        let mut raw = [0; SHA256_BYTES];
        let mut scratch = SecretBuffer::new(&mut raw);
        self.0
            .with_secret(|key| finish(mac(key, message.as_bytes())?, scratch.as_mut_slice()))?;
        let mut hex = Text::new(HEX_BYTES)?;
        hex.hex(scratch.as_slice())?;
        Ok(hex)
    }
}

fn derive_into(
    secret: &[u8],
    date: &str,
    region: &str,
    service: &str,
    slot: &mut [u8],
) -> Result<(), SigningError> {
    let mut prefix = [0; MAX_SECRET_BYTES + 4];
    let mut prefix = SecretBuffer::new(&mut prefix);
    let length = secret
        .len()
        .checked_add(4)
        .ok_or(SigningError::Credential)?;
    let input = prefix
        .as_mut_slice()
        .get_mut(..length)
        .ok_or(SigningError::Credential)?;
    let (marker, destination) = input.split_at_mut(4);
    marker.copy_from_slice(b"AWS4");
    destination.copy_from_slice(secret);
    finish(mac(input, date.as_bytes())?, slot)?;
    drop(prefix);
    for domain in [region, service, "aws4_request"] {
        let signer = mac(slot, domain.as_bytes())?;
        finish(signer, slot)?;
    }
    Ok(())
}
