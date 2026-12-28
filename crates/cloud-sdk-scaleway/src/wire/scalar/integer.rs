use super::{CodecError, Text, digits};

/// Parse an exact ProtoJSON int32 lexeme with the same grammar as [parse_i64].
pub fn parse_i32(value: &str) -> Result<i32, CodecError> {
    i32::try_from(parse_i64(value)?).map_err(|_| CodecError::InvalidInteger)
}

/// Parse an exact ProtoJSON uint32 lexeme with the same grammar as [parse_u64].
pub fn parse_u32(value: &str) -> Result<u32, CodecError> {
    u32::try_from(parse_u64(value)?).map_err(|_| CodecError::InvalidInteger)
}

/// Parse a bounded ProtoJSON int64 lexeme without binary floating point.
///
/// Accepts integer-valued decimal fractions and exponents; rejects rounding,
/// leading plus, integer zero-padding and whitespace. Do not pass JSON quotes.
pub fn parse_i64(value: &str) -> Result<i64, CodecError> {
    let magnitude = i128::from(unsigned(value.strip_prefix('-').unwrap_or(value))?);
    let signed = if value.starts_with('-') {
        magnitude.checked_neg().ok_or(CodecError::InvalidInteger)?
    } else {
        magnitude
    };
    i64::try_from(signed).map_err(|_| CodecError::InvalidInteger)
}

/// Parse a bounded ProtoJSON uint64 lexeme; negative spellings are rejected.
pub fn parse_u64(value: &str) -> Result<u64, CodecError> {
    unsigned(value)
}

/// Format a canonical int64 decimal string without JSON quotes.
pub fn encode_i64(value: i64) -> Result<Text, CodecError> {
    Text::format(format_args!("{value}"))
}

/// Format a canonical uint64 decimal string without JSON quotes.
pub fn encode_u64(value: u64) -> Result<Text, CodecError> {
    Text::format(format_args!("{value}"))
}

fn unsigned(value: &str) -> Result<u64, CodecError> {
    let error = CodecError::InvalidInteger;
    if value.len() > 64 {
        return Err(CodecError::Limit);
    }
    let (mantissa, exponent) = match value.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().map_err(|_| error)?),
        None => (value, 0),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) if digits(f) => (w, f),
        Some(_) => return Err(error),
        None => (mantissa, ""),
    };
    if !digits(whole) || (whole.starts_with('0') && whole.len() != 1) {
        return Err(error);
    }

    // Drop only trailing zeroes when shifting the decimal point left. Never
    // expand an exponent into a string or loop proportional to its magnitude.
    let all = whole.bytes().chain(fraction.bytes());
    if all.clone().all(|d| d == b'0') {
        return Ok(0);
    }
    let scale = exponent
        .checked_sub(i32::try_from(fraction.len()).map_err(|_| error)?)
        .ok_or(error)?;
    let total = whole.len().checked_add(fraction.len()).ok_or(error)?;
    let drop = usize::try_from(scale.min(0).unsigned_abs()).map_err(|_| error)?;
    let keep = total.checked_sub(drop).ok_or(error)?;
    if all.clone().skip(keep).any(|d| d != b'0') {
        return Err(error);
    }
    let integer = all
        .take(keep)
        .try_fold(0_u64, |acc, digit| {
            acc.checked_mul(10)?
                .checked_add(u64::from(digit.checked_sub(b'0')?))
        })
        .ok_or(error)?;
    let factor = 10_u64
        .checked_pow(scale.max(0).unsigned_abs())
        .ok_or(error)?;
    integer.checked_mul(factor).ok_or(error)
}
