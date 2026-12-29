//! no_std fixed-buffer writing helpers for provider crates.

mod encoder;
#[cfg(test)]
mod retry_tests;

pub use cloud_sdk_sanitization::sanitize_bytes;
pub use encoder::{
    SnapshotEncoder, encode_snapshot, encode_snapshot_bounded, measure_snapshot,
    measure_snapshot_bounded,
};

/// Returns the base-10 encoded length of an unsigned integer.
#[must_use]
pub const fn u64_encoded_len(mut value: u64) -> usize {
    let mut len = 1_usize;
    while value >= 10 {
        value /= 10;
        len = len.saturating_add(1);
    }
    len
}

/// Returns the checked percent-encoded length of one component.
pub fn percent_encoded_len<E: Copy>(value: &str, error: E) -> Result<usize, E> {
    let mut len = 0_usize;
    for byte in value.bytes() {
        let width = if is_unreserved(byte) { 1 } else { 3 };
        len = len.checked_add(width).ok_or(error)?;
    }
    Ok(len)
}

/// Returns the checked length of JSON string contents after escaping.
pub fn json_string_escaped_len<E: Copy>(value: &str, error: E) -> Result<usize, E> {
    json_escaped_len(value, error)
}

/// Returns the checked encoded length of a complete JSON string.
pub fn json_string_len<E: Copy>(value: &str, error: E) -> Result<usize, E> {
    json_escaped_len(value, error)?.checked_add(2).ok_or(error)
}

/// Writes one byte into a caller-owned buffer.
pub fn write_byte<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    byte: u8,
    error: E,
) -> Result<(), E> {
    let next = len.checked_add(1).ok_or(error)?;
    let slot = output.get_mut(*len).ok_or(error)?;
    *slot = byte;
    *len = next;
    Ok(())
}

/// Writes a string into a caller-owned buffer without escaping.
pub fn write_str<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    value: &str,
    error: E,
) -> Result<(), E> {
    let end = len.checked_add(value.len()).ok_or(error)?;
    let target = output.get_mut(*len..end).ok_or(error)?;
    target.copy_from_slice(value.as_bytes());
    *len = end;
    Ok(())
}

/// Writes a base-10 unsigned integer into a caller-owned buffer.
pub fn write_u64<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    mut value: u64,
    error: E,
) -> Result<(), E> {
    let required = u64_encoded_len(value);
    ensure_capacity(output, *len, required, error)?;
    if value == 0 {
        return write_byte(output, len, b'0', error);
    }

    let mut digits = [0u8; 20];
    let mut cursor = digits.len();
    while value != 0 {
        cursor = cursor.checked_sub(1).ok_or(error)?;
        let digit = u8::try_from(value % 10).map_err(|_| error)?;
        let slot = digits.get_mut(cursor).ok_or(error)?;
        *slot = b'0'.checked_add(digit).ok_or(error)?;
        value /= 10;
    }

    let encoded = digits.get(cursor..).ok_or(error)?;
    for byte in encoded {
        write_byte(output, len, *byte, error)?;
    }
    Ok(())
}

/// Writes a percent-encoded query component into a caller-owned buffer.
pub fn write_percent_encoded<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    value: &str,
    error: E,
) -> Result<(), E> {
    let required = percent_encoded_len(value, error)?;
    ensure_capacity(output, *len, required, error)?;
    for byte in value.bytes() {
        if is_unreserved(byte) {
            write_byte(output, len, byte, error)?;
        } else {
            write_byte(output, len, b'%', error)?;
            write_byte(output, len, hex_digit(byte >> 4), error)?;
            write_byte(output, len, hex_digit(byte & 0x0f), error)?;
        }
    }
    Ok(())
}

/// Writes JSON-string contents with required escaping, without surrounding quotes.
pub fn write_json_string_escaped<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    value: &str,
    error: E,
) -> Result<(), E> {
    let required = json_escaped_len(value, error)?;
    ensure_capacity(output, *len, required, error)?;
    for byte in value.bytes() {
        match byte {
            b'"' => write_str(output, len, "\\\"", error)?,
            b'\\' => write_str(output, len, "\\\\", error)?,
            b'\n' => write_str(output, len, "\\n", error)?,
            b'\r' => write_str(output, len, "\\r", error)?,
            b'\t' => write_str(output, len, "\\t", error)?,
            0x00..=0x1f => {
                write_str(output, len, "\\u00", error)?;
                write_byte(output, len, hex_digit(byte >> 4), error)?;
                write_byte(output, len, hex_digit(byte & 0x0f), error)?;
            }
            _ => write_byte(output, len, byte, error)?,
        }
    }
    Ok(())
}

/// Writes a complete JSON string with surrounding quotes.
pub fn write_json_string<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    value: &str,
    error: E,
) -> Result<(), E> {
    let required = json_string_len(value, error)?;
    ensure_capacity(output, *len, required, error)?;
    write_byte(output, len, b'"', error)?;
    write_json_string_escaped(output, len, value, error)?;
    write_byte(output, len, b'"', error)
}

fn json_escaped_len<E: Copy>(value: &str, error: E) -> Result<usize, E> {
    let mut len = 0_usize;
    for byte in value.bytes() {
        let encoded = match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 2,
            0x00..=0x1f => 6,
            _ => 1,
        };
        len = len.checked_add(encoded).ok_or(error)?;
    }
    Ok(len)
}

fn ensure_capacity<E: Copy>(
    output: &[u8],
    len: usize,
    additional: usize,
    error: E,
) -> Result<(), E> {
    let end = len.checked_add(additional).ok_or(error)?;
    output.get(len..end).ok_or(error)?;
    Ok(())
}

/// Writes `&` unless this is the first query pair.
pub fn write_query_separator<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    first: &mut bool,
    error: E,
) -> Result<(), E> {
    if *first {
        *first = false;
        return Ok(());
    }
    write_byte(output, len, b'&', error)
}

fn query_pair_len<E: Copy>(first: bool, key: &str, value_len: usize, error: E) -> Result<usize, E> {
    // Include '=' and any leading '&' in the reservation.
    percent_encoded_len(key, error)?
        .checked_add(if first { 1 } else { 2 })
        .and_then(|prefix| prefix.checked_add(value_len))
        .ok_or(error)
}

fn write_query_prefix<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    first: &mut bool,
    key: &str,
    value_len: usize,
    error: E,
) -> Result<(), E> {
    let required = query_pair_len(*first, key, value_len, error)?;
    ensure_capacity(output, *len, required, error)?;
    write_query_separator(output, len, first, error)?;
    write_percent_encoded(output, len, key, error)?;
    write_byte(output, len, b'=', error)
}

/// Writes a percent-encoded query key/value pair.
/// Insufficient capacity leaves the output, length and separator state unchanged.
pub fn write_query_pair<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    first: &mut bool,
    key: &str,
    value: &str,
    error: E,
) -> Result<(), E> {
    let value_len = percent_encoded_len(value, error)?;
    write_query_prefix(output, len, first, key, value_len, error)?;
    write_percent_encoded(output, len, value, error)
}

/// Writes a percent-encoded query key and base-10 integer value.
/// Insufficient capacity leaves the output, length and separator state unchanged.
pub fn write_query_u64<E: Copy>(
    output: &mut [u8],
    len: &mut usize,
    first: &mut bool,
    key: &str,
    value: u64,
    error: E,
) -> Result<(), E> {
    write_query_prefix(output, len, first, key, u64_encoded_len(value), error)?;
    write_u64(output, len, value, error)
}

pub(super) const fn is_unreserved(byte: u8) -> bool {
    matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~')
}

pub(super) const fn hex_digit(nibble: u8) -> u8 {
    match nibble {
        0 => b'0',
        1 => b'1',
        2 => b'2',
        3 => b'3',
        4 => b'4',
        5 => b'5',
        6 => b'6',
        7 => b'7',
        8 => b'8',
        9 => b'9',
        10 => b'A',
        11 => b'B',
        12 => b'C',
        13 => b'D',
        14 => b'E',
        _ => b'F',
    }
}

#[cfg(test)]
mod tests {
    use super::{
        write_json_string, write_percent_encoded, write_query_pair, write_query_u64, write_str,
        write_u64,
    };

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum TestError {
        TooSmall,
    }

    #[test]
    fn writes_decimal_numbers_including_zero() {
        let mut output = [0u8; 24];
        let mut len = 0;
        assert_eq!(
            write_u64(&mut output, &mut len, 0, TestError::TooSmall),
            Ok(())
        );
        assert_eq!(
            write_str(&mut output, &mut len, ",", TestError::TooSmall),
            Ok(())
        );
        assert_eq!(
            write_u64(&mut output, &mut len, u64::MAX, TestError::TooSmall),
            Ok(())
        );
        let written = output
            .get(..len)
            .and_then(|bytes| core::str::from_utf8(bytes).ok());
        assert_eq!(written, Some("0,18446744073709551615"));
    }

    #[test]
    fn reports_too_small_buffers() {
        let mut output = [0u8; 2];
        let mut len = 0;
        assert_eq!(
            write_u64(&mut output, &mut len, 100, TestError::TooSmall),
            Err(TestError::TooSmall)
        );
    }

    #[test]
    fn writes_percent_encoded_components_and_pairs() {
        let mut output = [0u8; 64];
        let mut len = 0;
        assert_eq!(
            write_percent_encoded(&mut output, &mut len, "env=prod", TestError::TooSmall),
            Ok(())
        );
        let encoded = output
            .get(..len)
            .and_then(|bytes| core::str::from_utf8(bytes).ok());
        assert_eq!(encoded, Some("env%3Dprod"));

        let mut output = [0u8; 64];
        let mut len = 0;
        let mut first = true;
        assert_eq!(
            write_query_pair(
                &mut output,
                &mut len,
                &mut first,
                "label_selector",
                "env=prod",
                TestError::TooSmall,
            ),
            Ok(())
        );
        assert_eq!(
            write_query_u64(
                &mut output,
                &mut len,
                &mut first,
                "page",
                0,
                TestError::TooSmall
            ),
            Ok(())
        );
        let query = output
            .get(..len)
            .and_then(|bytes| core::str::from_utf8(bytes).ok());
        assert_eq!(query, Some("label_selector=env%3Dprod&page=0"));
    }

    #[test]
    fn writes_json_strings_with_required_escaping() {
        let mut output = [0u8; 96];
        let mut len = 0;
        assert_eq!(
            write_json_string(
                &mut output,
                &mut len,
                "line\n\"quoted\"\\slash\t\u{001f}",
                TestError::TooSmall,
            ),
            Ok(())
        );
        let json = output
            .get(..len)
            .and_then(|bytes| core::str::from_utf8(bytes).ok());
        assert_eq!(json, Some("\"line\\n\\\"quoted\\\"\\\\slash\\t\\u001F\""));
    }

    #[test]
    fn json_writes_are_atomic_when_capacity_is_insufficient() {
        let mut output = [0xa5_u8; 7];
        let original = output;
        let mut len = 2;
        assert_eq!(
            write_json_string(
                &mut output,
                &mut len,
                "token=classified",
                TestError::TooSmall,
            ),
            Err(TestError::TooSmall)
        );
        assert_eq!(len, 2);
        assert_eq!(output, original);
    }

    #[test]
    fn json_writes_are_atomic_at_every_undersized_capacity() {
        let value = "line\n\"quoted\"\\slash\t\u{001f}";
        let mut complete = [0_u8; 96];
        let mut complete_len = 0;
        assert_eq!(
            write_json_string(&mut complete, &mut complete_len, value, TestError::TooSmall,),
            Ok(())
        );

        for capacity in 0..complete_len {
            let mut output = [0xa5_u8; 96];
            let original = output;
            let mut len = 0;
            assert_eq!(
                write_json_string(
                    output.get_mut(..capacity).unwrap_or_default(),
                    &mut len,
                    value,
                    TestError::TooSmall,
                ),
                Err(TestError::TooSmall)
            );
            assert_eq!(len, 0);
            assert_eq!(output, original);
        }
    }
}
