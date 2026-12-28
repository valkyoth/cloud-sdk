use super::Error;
use crate::wire::aws_query::Service;

/// XML 1.0 character repertoire used for queue payloads and attributes.
pub(crate) fn valid_chars(text: &str) -> bool {
    text.chars().all(|c| matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
}

pub(crate) fn attribute_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
        && !s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("aws."))
        && !s
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("amazon."))
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub(crate) fn dedup_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Validate the canonical padded Base64 representation supplied by the
/// caller's binary codec, including zero unused bits. Never transcode here.
pub(crate) fn binary_len(value: &str) -> Result<usize, Error> {
    if value.is_empty() || !value.len().is_multiple_of(4) || value.len() > 349_528 {
        return Err(Error::Invalid);
    }
    let raw = value.trim_end_matches('=');
    let pad = value.len().checked_sub(raw.len()).ok_or(Error::Invalid)?;
    let last = raw.as_bytes().last().ok_or(Error::Invalid)?;
    let canonical = match pad {
        0 => true,
        1 => b"AEIMQUYcgkosw048".contains(last),
        2 => b"AQgw".contains(last),
        _ => false,
    };
    if !canonical
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return Err(Error::Invalid);
    }
    (value.len() / 4)
        .checked_mul(3)
        .and_then(|n| n.checked_sub(pad))
        .ok_or(Error::Limit)
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|v| v.is_ascii_digit())
}

// Compare decimal order and significant digits without float rounding or
// expanding an exponent. This also guarantees valid unquoted JSON numbers.
pub(crate) fn decimal(service: Service, input: &str) -> Result<(), Error> {
    if input.len() > 256 {
        return Err(Error::Limit);
    }
    let magnitude = input.strip_prefix('-').unwrap_or(input);
    let (mantissa, exp) = match magnitude.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().map_err(|_| Error::Invalid)?),
        None => (magnitude, 0),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) if digits(f) => (w, f),
        Some(_) => return Err(Error::Invalid),
        None => (mantissa, ""),
    };
    if !digits(whole) || (whole.len() > 1 && whole.starts_with('0')) {
        return Err(Error::Invalid);
    }
    let mut significant = whole
        .bytes()
        .chain(fraction.bytes())
        .enumerate()
        .filter(|(_, b)| *b != b'0');
    let Some((first, lead)) = significant.next() else {
        return Ok(());
    };
    let last = significant.last().map_or(first, |(i, _)| i);
    let precision = last
        .checked_sub(first)
        .and_then(|d| d.checked_add(1))
        .ok_or(Error::Limit)?;
    let position = |index: usize| {
        let start = i32::try_from(whole.len()).ok()?;
        start
            .checked_sub(i32::try_from(index).ok()?)?
            .checked_sub(1)?
            .checked_add(exp)
    };
    let order = position(first).ok_or(Error::Invalid)?;
    let allowed = match service {
        Service::Sqs => {
            precision <= 38
                && (-128..=126).contains(&order)
                && (order != 126 || (lead == b'1' && precision == 1))
        }
        Service::Sns => {
            position(last).is_some_and(|n| n >= -5)
                && order <= 9
                && (order != 9 || (lead == b'1' && precision == 1))
        }
    };
    if !allowed {
        return Err(Error::Invalid);
    }
    Ok(())
}
