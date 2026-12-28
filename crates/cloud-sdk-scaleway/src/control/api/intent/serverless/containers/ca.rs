use super::*;
use cloud_sdk_sanitization::SecretBuffer;

// This route returns scaleway.std.File in a JSON envelope, not Instance's raw-body protocol.
// Accept a bounded PEM certificate, never keys, paths, URLs or implicit trust installation.
pub(super) fn check(data: &Value) -> Result<()> {
    data.required("name")?.with_text(|v| {
        text(v, 128)?;
        valid(
            !v.starts_with('.')
                && !v.contains("..")
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')),
        )
    })??;
    valid(data.required("content_type")?.with_text(|v| {
        matches!(
            v,
            "application/x-pem-file"
                | "application/x-x509-ca-cert"
                | "text/plain"
                | "application/octet-stream"
        )
    })?)?;
    data.required("content")?.with_text(|encoded| {
        bound(encoded.len(), 65_536)?;
        let mut bytes = alloc::vec::Vec::new();
        bytes
            .try_reserve_exact(encoded.len())
            .map_err(|_| ContractError::Allocation)?;
        bytes.extend_from_slice(encoded.as_bytes());
        let mut protected = SecretBuffer::new(&mut bytes);
        let pem = base64_ng::STANDARD
            .decode_in_place(protected.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        let body = core::str::from_utf8(pem)
            .map_err(|_| ContractError::Value)?
            .trim_ascii()
            .strip_prefix("-----BEGIN CERTIFICATE-----")
            .and_then(|v| v.strip_suffix("-----END CERTIFICATE-----"))
            .ok_or(ContractError::Value)?;
        valid((body.starts_with('\n') || body.starts_with("\r\n")) && body.ends_with('\n'))?;
        let mut scratch = alloc::vec::Vec::new();
        scratch
            .try_reserve_exact(body.len())
            .map_err(|_| ContractError::Allocation)?;
        scratch.extend(body.bytes().filter(|v| !matches!(v, b'\r' | b'\n')));
        let mut protected = SecretBuffer::new(&mut scratch);
        let der = base64_ng::STANDARD
            .decode_in_place(protected.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        bound(der.len(), 32_768)?;
        // Framing only, not X.509 validation.
        let sequence = match &*der {
            [0x30, n @ 64..=127, body @ ..] if usize::from(*n) == body.len() => body,
            [0x30, 0x81, n @ 128..=255, body @ ..] if usize::from(*n) == body.len() => body,
            [0x30, 0x82, hi @ 1..=255, lo, body @ ..]
                if usize::from(u16::from_be_bytes([*hi, *lo])) == body.len() =>
            {
                body
            }
            _ => return Err(ContractError::Value),
        };
        valid(sequence.first() == Some(&0x30))
    })?
}
