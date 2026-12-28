//! Validate the supported S3 query profile without reconstructing the URL.
//! The service verifies the MAC. Never request signing credentials here.
use super::*;
use crate::wire::scalar::Timestamp;
use ArchiveError::Query as Invalid;
use cloud_sdk::{authentication::SigningKeyId, transport::RequestQuery};

const WEEK: u64 = 7 * 24 * 60 * 60;

#[derive(Default)]
struct Parameters<'a> {
    algorithm: Option<&'a str>,
    scope: Option<&'a str>,
    date: Option<&'a str>,
    ttl: Option<&'a str>,
    signed: Option<&'a str>,
    signature: Option<&'a str>,
}

pub(super) fn profile(
    target: RequestTarget<'_>,
    region: Region,
    validity: PermitValidity,
) -> Result<(StreamKind, StreamSinkMode), ArchiveError> {
    let RequestQuery::Canonical(query) = target.query() else {
        return Err(Invalid);
    };
    let mut params = Parameters::default();
    for pair in query.pairs() {
        let field = match pair.key() {
            "X-Amz-Algorithm" => &mut params.algorithm,
            "X-Amz-Credential" => &mut params.scope,
            "X-Amz-Date" => &mut params.date,
            "X-Amz-Expires" => &mut params.ttl,
            "X-Amz-SignedHeaders" => &mut params.signed,
            "X-Amz-Signature" => &mut params.signature,
            _ => return Err(Invalid),
        };
        if field.replace(pair.value().ok_or(Invalid)?).is_some() {
            return Err(Invalid);
        }
    }
    let sig = params.signature.ok_or(Invalid)?;
    if params.algorithm != Some("AWS4-HMAC-SHA256")
        || sig.len() != 64
        || !sig
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(Invalid);
    }
    let date = params.date.ok_or(Invalid)?;
    scope(params.scope.ok_or(Invalid)?, region, date)?;
    window(date, params.ttl.ok_or(Invalid)?, validity)?;
    match params.signed {
        Some("content-length%3Bcontent-type%3Bhost") => {
            Ok((StreamKind::FiniteUpload, StreamSinkMode::Direct))
        }
        Some("host") => Ok((StreamKind::FiniteDownload, StreamSinkMode::Transactional)),
        _ => Err(ArchiveError::Headers),
    }
}

fn scope(value: &str, region: Region, date: &str) -> Result<(), ArchiveError> {
    let mut parts = value.split("%2F");
    let key = parts.next().ok_or(Invalid)?;
    SigningKeyId::new(key).map_err(|_| Invalid)?;
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || parts.next() != Some(date.get(..8).ok_or(Invalid)?)
        || parts.next() != Some(region.as_str())
        || parts.next() != Some("s3")
        || parts.next() != Some("aws4_request")
        || parts.next().is_some()
    {
        return Err(Invalid);
    }
    Ok(())
}

fn window(date: &str, ttl: &str, validity: PermitValidity) -> Result<(), ArchiveError> {
    if date.len() != 16
        || date.get(8..9) != Some("T")
        || !date.ends_with('Z')
        || ttl.starts_with('0')
        || !ttl.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Invalid);
    }
    let ttl = ttl.parse::<u64>().map_err(|_| Invalid)?;
    if !(1..=WEEK).contains(&ttl) {
        return Err(Invalid);
    }
    // Only insert the RFC 3339 separators. Delegate the calendar and epoch
    // conversion to the provider's existing checked timestamp codec.
    let mut rfc = *b"0000-00-00T00:00:00Z";
    let mut input = date.bytes();
    for byte in &mut rfc {
        if !matches!(*byte, b'-' | b':') {
            let item = input.next().ok_or(Invalid)?;
            if *byte == b'0' && !item.is_ascii_digit() {
                return Err(Invalid);
            }
            *byte = item;
        }
    }
    let stamp =
        Timestamp::parse(core::str::from_utf8(&rfc).map_err(|_| Invalid)?).map_err(|_| Invalid)?;
    let issued = u64::try_from(stamp.seconds()).map_err(|_| Invalid)?;
    let expires = issued.checked_add(ttl).ok_or(Invalid)?;
    if validity.issued_at().as_seconds() < issued || validity.expires_at().as_seconds() > expires {
        return Err(ArchiveError::Validity);
    }
    Ok(())
}
