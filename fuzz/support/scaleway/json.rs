//! Compare the protected tree to serde_json without rounding lexical numbers.
use cloud_sdk_scaleway::wire::{
    CodecError,
    json::{Kind, Value, decode},
};
use serde_json::Value as Reference;

// Only scan an already accepted document. Keep the original number spans,
// including signed zero and exponents, which serde_json may normalize.
fn source_numbers(mut input: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut quoted = false;
    core::iter::from_fn(move || {
        while let Some((&byte, rest)) = input.split_first() {
            match byte {
                b'"' => quoted = !quoted,
                b'\\' if quoted => {
                    input = rest.get(1..).unwrap_or_default();
                    continue;
                }
                b'-' | b'0'..=b'9' if !quoted => {
                    let end = input
                        .iter()
                        .position(|b| !matches!(b, b'0'..=b'9' | b'.' | b'-' | b'+' | b'e' | b'E'))
                        .unwrap_or(input.len());
                    let (token, tail) = input.split_at(end);
                    input = tail;
                    return Some(token);
                }
                _ => {}
            }
            input = rest;
        }
        None
    })
}

fn check_spans<'a>(value: &Value, numbers: &mut impl Iterator<Item = &'a [u8]>, depth: usize) {
    assert!(depth <= 32);
    match value.kind() {
        Kind::Number => {
            let bytes = numbers.next().expect("number in source");
            let token = core::str::from_utf8(bytes).expect("ASCII number");
            assert_eq!(value.with_number(|n| n == token), Ok(true));
            assert_eq!(value.signed().ok(), token.parse::<i64>().ok());
            assert_eq!(value.unsigned().ok(), token.parse::<u64>().ok());
        }
        Kind::Object => value
            .visit_fields(|_, child| {
                check_spans(child, numbers, depth + 1);
                Ok(())
            })
            .expect("object fields"),
        Kind::Array => {
            for child in value.array().expect("array") {
                check_spans(child, numbers, depth + 1);
            }
        }
        _ => {}
    }
}

fn compare(value: &Value, other: &Reference, depth: usize) {
    assert!(depth <= 32);
    match other {
        Reference::Null => assert_eq!(value.kind(), Kind::Null),
        Reference::Bool(b) => assert_eq!(value.boolean(), Ok(*b)),
        Reference::String(s) => assert_eq!(value.with_text(|v| v == s), Ok(true)),
        Reference::Number(number) => {
            assert_eq!(value.kind(), Kind::Number);
            // serde_json represents -0, fractions and overflowing integers
            // as floats. Their original spelling is checked separately.
            if !number.is_f64() {
                assert_eq!(value.signed().ok(), number.as_i64());
                assert_eq!(value.unsigned().ok(), number.as_u64());
            }
        }
        Reference::Array(items) => {
            let array = value.array().expect("array view");
            assert_eq!(array.len(), items.len());
            for (child, reference) in array.iter().zip(items) {
                compare(child, reference, depth + 1);
            }
        }
        Reference::Object(items) => {
            let mut seen = 0;
            value
                .visit_fields(|key, child| {
                    assert!(core::ptr::eq(value.required(key)?, child));
                    compare(child, items.get(key).expect("same field"), depth + 1);
                    seen += 1;
                    Ok(())
                })
                .expect("object view");
            assert_eq!(seen, items.len());
        }
    }
}

pub fn exercise(data: &[u8]) -> bool {
    assert_eq!(
        decode(data, data.len().saturating_sub(1)).err(),
        Some(CodecError::Limit)
    );
    let Ok(value) = decode(data, data.len()) else {
        return false;
    };
    assert_eq!(format!("{value:?}"), "Value([redacted])");
    let mut numbers = source_numbers(data);
    check_spans(&value, &mut numbers, 0);
    assert!(numbers.next().is_none());
    match serde_json::from_slice::<Reference>(data) {
        Ok(reference) => compare(&value, &reference, 0),
        // The SDK and serde_json can round differently near the finite f64 boundary.
        Err(err) => assert!(err.to_string().starts_with("number out of range")),
    }
    let mut trailing = data.to_vec();
    trailing.push(b'!');
    assert!(decode(&trailing, trailing.len()).is_err());
    true
}

#[test]
fn original_number_spans_survive_strings_escapes_and_rounding() {
    let data = include_bytes!("../../seeds/scaleway_json/spans.seed");
    let spellings = [
        "-0",
        "0.00",
        "1.2300E+04",
        "-2e-05",
        "9007199254740993",
        "-9223372036854775808",
        "18446744073709551615",
        "18446744073709551616",
    ];
    assert!(source_numbers(data).eq(spellings.map(str::as_bytes)));
    assert!(exercise(data));
}
