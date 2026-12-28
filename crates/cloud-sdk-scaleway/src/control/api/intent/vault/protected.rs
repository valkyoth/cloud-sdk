use super::*;
use crate::credentials::OneTimeSecret;
use cloud_sdk_sanitization::SecretBoxBytes;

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

pub(super) fn take(value: Observed<'_>, max: usize) -> Result<SecretBoxBytes> {
    value.inspect(|text| {
        decode_box(text, max, |n| {
            SecretBoxBytes::try_zeroed(n, max).map_err(|_| ContractError::Allocation)
        })
    })?
}

fn decode_box(
    text: &str,
    max: usize,
    allocate: impl FnOnce(usize) -> Result<SecretBoxBytes>,
) -> Result<SecretBoxBytes> {
    let codec = base64_ng::ct::STANDARD;
    let size = codec
        .decoded_len(text.as_bytes())
        .map_err(|_| ContractError::Value)?;
    limit(size, max)?;
    valid(size != 0)?;
    let mut secret = allocate(size)?;
    secret.with_secret_mut(|slot| {
        let written = codec
            .decode_slice_clear_tail(text.as_bytes(), slot)
            .map_err(|_| ContractError::Value)?;
        valid(written == size && written == slot.len())
    })?;
    Ok(secret)
}

pub(super) fn once(item: Observed<'_>, max: usize) -> Result<OneTimeSecret> {
    OneTimeSecret::from_protected(take(item, max)?).map_err(|_| ContractError::Limit)
}

#[cfg(test)]
#[test]
fn decode_reserves_only_after_bounds_and_propagates_allocation_failure() {
    let fail = |_| Err(ContractError::Allocation);
    for (input, expected) in [
        ("", ContractError::Value),
        ("%%%%", ContractError::Value),
        ("AQID", ContractError::Limit),
        ("AQ==", ContractError::Allocation),
    ] {
        assert_eq!(decode_box(input, 2, fail).err(), Some(expected));
    }
}
