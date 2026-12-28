use super::CodecError;
use cloud_sdk::buffer::{SnapshotEncoder, encode_snapshot_bounded};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::fmt;

/// Encoded bytes in a caller-owned buffer. The full buffer is cleared on drop.
///
/// Inputs and any copies made by the consumer remain the caller's responsibility.
/// Validation, limit, and capacity failures leave the destination untouched.
pub struct Encoded<'a> {
    storage: SecretBuffer<'a>,
    len: usize,
}

impl<'a> Encoded<'a> {
    pub(super) fn write<S: Copy>(
        value: S,
        output: &'a mut [u8],
        max_bytes: usize,
        encode: fn(S, &mut SnapshotEncoder<'_, CodecError>) -> Result<(), CodecError>,
    ) -> Result<Self, CodecError> {
        let len =
            encode_snapshot_bounded(value, output, max_bytes, CodecError::BufferTooSmall, encode)?;
        let mut storage = SecretBuffer::new(output);
        sanitize_bytes(
            storage
                .as_mut_slice()
                .get_mut(len..)
                .ok_or(CodecError::BufferTooSmall)?,
        );
        Ok(Self { storage, len })
    }

    /// Borrow the exact bytes for signing or transport, excluding spare capacity.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.storage.as_slice().get(..self.len).unwrap_or_default()
    }

    /// Borrow a text encoding, validating UTF-8 even for a binary body.
    pub fn as_str(&self) -> Result<&str, CodecError> {
        core::str::from_utf8(self.as_bytes()).map_err(|_| CodecError::InvalidUtf8)
    }
}

impl fmt::Debug for Encoded<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Encoded([redacted])")
    }
}
