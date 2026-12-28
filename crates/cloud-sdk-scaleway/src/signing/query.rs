use alloc::vec::Vec;
use cloud_sdk::transport::{CanonicalQuery, MAX_REQUEST_TARGET_BYTES, RequestQuery, RequestTarget};
use core::fmt::Write;

use super::{SigningError, text::Text};

pub(super) fn parameters(
    access: &str,
    scope: &str,
    timestamp: &str,
    ttl: u32,
    names: &str,
) -> Result<Text, SigningError> {
    let bound = names
        .len()
        .saturating_mul(3)
        .saturating_add(access.len())
        .saturating_add(256);
    let mut extra = Text::new(bound.min(MAX_REQUEST_TARGET_BYTES))?;
    extra.write_str("X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=")?;
    extra.encode(access.as_bytes(), false)?;
    extra.write_str("%2F")?;
    extra.encode(scope.as_bytes(), false)?;
    write!(
        extra,
        "&X-Amz-Date={timestamp}&X-Amz-Expires={ttl}&X-Amz-SignedHeaders="
    )?;
    extra.encode(names.as_bytes(), false)?;
    Ok(extra)
}

pub(super) fn canonical(
    query: RequestQuery<'_>,
    extra: Option<&Text>,
    out: &mut Text,
) -> Result<(), SigningError> {
    let original = match query {
        RequestQuery::Absent => None,
        RequestQuery::Canonical(query) => Some(query),
        RequestQuery::ProviderLink(_) | RequestQuery::Form(_) => return Err(SigningError::Query),
    };
    let extra = extra
        .map(|text| CanonicalQuery::new(text.as_str()))
        .transpose()
        .map_err(|_| SigningError::Query)?;
    let count = original
        .map_or(0, |q| q.pairs().count())
        .saturating_add(extra.map_or(0, |q| q.pairs().count()));
    let mut pairs = Vec::new();
    pairs
        .try_reserve_exact(count)
        .map_err(|_| SigningError::Allocation)?;
    // Core has already enforced uppercase percent escapes, no '+', and
    // unescaped unreserved bytes. Preserve repeated keys, even exact duplicates.
    if let Some(query) = original {
        for pair in query.pairs() {
            let name = pair.key();
            if name
                .get(..6)
                .is_some_and(|s| s.eq_ignore_ascii_case("x-amz-"))
                || [
                    "AWSAccessKeyId",
                    "Signature",
                    "Expires",
                    "Authorization",
                    "SecurityToken",
                    "SignatureVersion",
                    "SignatureMethod",
                    "X-Auth-Token",
                ]
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
            {
                return Err(SigningError::Query);
            }
            pairs.push((name, pair.value().unwrap_or_default()));
        }
    }
    if let Some(query) = extra {
        pairs.extend(
            query
                .pairs()
                .map(|pair| (pair.key(), pair.value().unwrap_or_default())),
        );
    }
    pairs.sort_unstable();
    for (index, (key, value)) in pairs.into_iter().enumerate() {
        if index != 0 {
            out.write_char('&')?;
        }
        write!(out, "{key}={value}")?;
    }
    Ok(())
}

pub(super) fn target(
    original: RequestTarget<'_>,
    extra: &Text,
    signature: &str,
) -> Result<Text, SigningError> {
    let bound = original
        .len()
        .saturating_add(extra.as_str().len())
        .saturating_add(96);
    let mut result = Text::new(bound.min(MAX_REQUEST_TARGET_BYTES))?;
    result.write_str(original.as_str())?;
    match original.query().as_str() {
        None => result.write_char('?')?,
        Some("") => {}
        Some(_) => result.write_char('&')?,
    }
    write!(result, "{}&X-Amz-Signature={signature}", extra.as_str())?;
    RequestTarget::new(result.as_str()).map_err(|_| SigningError::Query)?;
    Ok(result)
}
