use super::*;
use cloud_sdk_sanitization::SecretBuffer;

// This is a PEM file inside a JSON File, never a trust decision or a path.
pub(super) fn check(data: &Value) -> Result<()> {
    data.required("name")?.with_text(|v| {
        bound(v.len(), 128)?;
        token(v)?;
        valid(!v.starts_with('.') && !v.contains(".."))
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
    data.required("content")?.with_text(decode)?
}

fn decode(encoded: &str) -> Result<()> {
    bound(encoded.len(), 65_536)?;
    let mut scratch = alloc::vec::Vec::new();
    scratch
        .try_reserve_exact(encoded.len())
        .map_err(|_| ContractError::Allocation)?;
    scratch.extend_from_slice(encoded.as_bytes());
    let mut protected = SecretBuffer::new(&mut scratch);
    let pem = base64_ng::STANDARD
        .decode_in_place(protected.as_mut_slice())
        .map_err(|_| ContractError::Value)?;

    // Compact the armored payload in the same scrubbed buffer.
    let begin = b"-----BEGIN CERTIFICATE-----";
    let end = b"-----END CERTIFICATE-----";
    let body = pem
        .trim_ascii_end()
        .strip_prefix(begin)
        .and_then(|v| v.strip_suffix(end))
        .ok_or(ContractError::Value)?;
    valid((body.starts_with(b"\n") || body.starts_with(b"\r\n")) && body.ends_with(b"\n"))?;
    let len = body.len();
    let mut used = 0usize;
    for offset in 0..len {
        let index = begin
            .len()
            .checked_add(offset)
            .ok_or(ContractError::Limit)?;
        let byte = *pem.get(index).ok_or(ContractError::Value)?;
        if !matches!(byte, b'\n' | b'\r') {
            *pem.get_mut(used).ok_or(ContractError::Value)? = byte;
            used = used.checked_add(1).ok_or(ContractError::Limit)?;
        }
    }
    let bytes = pem.get_mut(..used).ok_or(ContractError::Value)?;
    let der = base64_ng::STANDARD
        .decode_in_place(bytes)
        .map_err(|_| ContractError::Value)?;
    bound(der.len(), 32_768)?;
    // Reject truncated or concatenated DER. No X.509 validation.
    let (size, content) = match &*der {
        [0x30, n @ 64..=127, body @ ..] | [0x30, 0x81, n @ 128..=255, body @ ..] => {
            (usize::from(*n), body)
        }
        [0x30, 0x82, hi @ 1..=255, lo, body @ ..] => {
            (usize::from(u16::from_be_bytes([*hi, *lo])), body)
        }
        _ => return Err(ContractError::Value),
    };
    valid(content.len() == size && content.first() == Some(&0x30))
}
