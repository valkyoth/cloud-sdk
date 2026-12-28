use super::*;

// Compare slice identity (address and length), never secret contents. This
// also rejects a prefix, a second allocation or an unguarded look-alike.
pub(super) fn input(
    s: Subject<'_>,
    name: &str,
    expected: Option<&SecretBuffer<'_>>,
    max: usize,
) -> Result<()> {
    match (expected, s.get(name)) {
        (None, None) => Ok(()),
        (Some(guard), Some(Part::Bytes(raw))) => {
            confirm(core::ptr::eq(*raw, guard.as_slice()))?;
            limit(raw.len(), max)?;
            valid(!raw.is_empty())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn encoded(data: &Value, name: &str, max: usize) -> Result<usize> {
    data.required(name)?.with_text(|text| {
        let n = base64_ng::ct::STANDARD
            .decoded_len(text.as_bytes())
            .map_err(|_| ContractError::Value)?;
        limit(n, max)?;
        valid(n > 0)?;
        Ok(n)
    })?
}

pub(super) fn decode<'a>(
    item: Observed<'_>,
    scratch: &'a mut SecretBuffer<'_>,
) -> Result<&'a [u8]> {
    let count = item
        .inspect(|value| {
            base64_ng::ct::STANDARD
                .decode_slice_clear_tail(value.as_bytes(), scratch.as_mut_slice())
        })?
        .map_err(|_| ContractError::Limit)?;
    scratch.as_slice().get(..count).ok_or(ContractError::Limit)
}
