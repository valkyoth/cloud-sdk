use cloud_sdk_sanitization::SecretBuffer;
use md5::{Digest, Md5};

use super::{Error, Result, Text};

pub(super) fn base64(value: &[u8]) -> Result<Text> {
    let mut buffer = [0; 44];
    let mut encoded = SecretBuffer::new(&mut buffer);
    let len = base64_ng::STANDARD
        .encode_slice(value, encoded.as_mut_slice())
        .map_err(|_| Error::Limit)?;
    let bytes = encoded.as_slice().get(..len).ok_or(Error::Limit)?;
    Text::copy(core::str::from_utf8(bytes).map_err(|_| Error::Input)?)
}

// S3 Content-MD5 is a wire compatibility field only. Authentication and
// request integrity are still provided by SigV4 with SHA-256.
pub(super) fn content_md5(value: &[u8]) -> Result<Text> {
    let mut bytes = [0; 16];
    let mut guard = SecretBuffer::new(&mut bytes);
    let mut hasher = Md5::new();
    hasher.update(value);
    hasher.finalize_into(guard.as_mut_slice().try_into().map_err(|_| Error::Limit)?);
    base64(guard.as_slice())
}

/// A full SHA-256 digest over exact decoded bytes, not an ETag or composite hash.
#[derive(Eq, PartialEq)]
pub struct Checksum([u8; 32]);

impl Checksum {
    /// Compute an object, range or individual part checksum.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        let mut hash = sha2::Sha256::new();
        hash.update(bytes);
        Self::finish(hash)
    }

    pub(super) fn finish(hash: sha2::Sha256) -> Self {
        let mut output = Self([0; 32]);
        hash.finalize_into((&mut output.0).into());
        output
    }

    /// Parse canonical padded Base64 with exactly 32 decoded bytes.
    pub fn from_base64(value: &str) -> Result<Self> {
        if value.len() != 44 {
            return Err(Error::Integrity);
        }
        let mut out = Self([0; 32]);
        let n = base64_ng::STANDARD
            .decode_slice(value.as_bytes(), &mut out.0)
            .map_err(|_| Error::Integrity)?;
        if n != 32 || out.base64()?.as_str() != value {
            return Err(Error::Integrity);
        }
        Ok(out)
    }

    /// Encode the service header value.
    pub fn base64(&self) -> Result<Text> {
        base64(&self.0)
    }

    /// Raw digest for an independent comparison or multipart computation.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl core::fmt::Debug for Checksum {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Checksum([redacted])")
    }
}

impl Drop for Checksum {
    fn drop(&mut self) {
        cloud_sdk_sanitization::sanitize_bytes(&mut self.0);
    }
}
