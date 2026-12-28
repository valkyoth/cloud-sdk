use super::*;
use cloud_sdk_sanitization::SecretBuffer;

// Envelope and framing checks only: no X.509 validation or trust decision.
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
    let der_allowed = data.required("content_type")?.with_text(|v| match v {
        "application/x-pem-file" | "text/plain" => Ok(false),
        "application/x-x509-ca-cert" | "application/pkix-cert" | "application/octet-stream" => {
            Ok(true)
        }
        _ => Err(ContractError::Value),
    })??;
    data.required("content")?.with_text(|value| {
        bound(value.len(), 65536)?;
        let mut bytes = alloc::vec::Vec::new();
        bytes
            .try_reserve_exact(value.len())
            .map_err(|_| ContractError::Allocation)?;
        bytes.extend_from_slice(value.as_bytes());
        let mut buffer = SecretBuffer::new(&mut bytes);
        let raw = base64_ng::STANDARD
            .decode_in_place(buffer.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        if der_allowed && raw.first() == Some(&0x30) {
            return framing(raw);
        }
        let pem = core::str::from_utf8(raw)
            .map_err(|_| ContractError::Value)?
            .trim_ascii();
        let body = pem
            .strip_prefix("-----BEGIN CERTIFICATE-----")
            .and_then(|v| v.strip_suffix("-----END CERTIFICATE-----"))
            .ok_or(ContractError::Value)?;
        valid((body.starts_with('\n') || body.starts_with("\r\n")) && body.ends_with('\n'))?;
        let mut compact = alloc::vec::Vec::new();
        compact
            .try_reserve_exact(body.len())
            .map_err(|_| ContractError::Allocation)?;
        compact.extend(body.bytes().filter(|v| !matches!(v, b'\n' | b'\r')));
        let mut encoded = SecretBuffer::new(&mut compact);
        framing(
            base64_ng::STANDARD
                .decode_in_place(encoded.as_mut_slice())
                .map_err(|_| ContractError::Value)?,
        )
    })?
}

fn framing(der: &[u8]) -> Result<()> {
    bound(der.len(), 32_768)?;
    let value = match der {
        [0x30, n @ 64..=127, body @ ..] if usize::from(*n) == body.len() => body,
        [0x30, 0x81, n @ 128..=255, body @ ..] if usize::from(*n) == body.len() => body,
        [0x30, 0x82, high @ 1..=255, low, body @ ..]
            if usize::from(u16::from_be_bytes([*high, *low])) == body.len() =>
        {
            body
        }
        _ => return Err(ContractError::Value),
    };
    valid(value.first() == Some(&0x30))
}
