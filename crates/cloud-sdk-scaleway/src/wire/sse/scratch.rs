use super::CodecError;
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};

pub(super) struct Scratch<'a> {
    storage: SecretBuffer<'a>,
    used: usize,
}

impl<'a> Scratch<'a> {
    pub(super) fn new(bytes: &'a mut [u8]) -> Self {
        Self {
            storage: SecretBuffer::new(bytes),
            used: 0,
        }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        let end = self
            .used
            .checked_add(bytes.len())
            .ok_or(CodecError::Limit)?;
        self.storage
            .as_mut_slice()
            .get_mut(self.used..end)
            .ok_or(CodecError::Limit)?
            .copy_from_slice(bytes);
        self.used = end;
        Ok(())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.used == 0
    }

    pub(super) fn text(&self) -> Result<&str, CodecError> {
        let bytes = self
            .storage
            .as_slice()
            .get(..self.used)
            .ok_or(CodecError::Limit)?;
        core::str::from_utf8(bytes).map_err(|_| CodecError::InvalidUtf8)
    }

    pub(super) fn clear(&mut self) {
        sanitize_bytes(
            self.storage
                .as_mut_slice()
                .get_mut(..self.used)
                .unwrap_or_default(),
        );
        self.used = 0;
    }

    pub(super) fn replace(&mut self, value: &str) -> Result<(), CodecError> {
        self.clear();
        self.push(value.as_bytes())
    }
}
