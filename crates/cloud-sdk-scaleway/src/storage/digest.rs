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
