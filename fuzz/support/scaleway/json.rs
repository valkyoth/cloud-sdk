//! Compare the protected tree to serde_json without rounding lexical numbers.
use cloud_sdk_scaleway::wire::{
    CodecError,
    json::{Kind, Value, decode},
};
use serde_json::Value as Reference;

fn compare(value: &Value, other: &Reference, depth: usize) {
    assert!(depth <= 32);
    match other {
        Reference::Null => assert_eq!(value.kind(), Kind::Null),
        Reference::Bool(b) => assert_eq!(value.boolean(), Ok(*b)),
        Reference::String(s) => assert_eq!(value.with_text(|v| v == s), Ok(true)),
        Reference::Number(_) => {
            assert_eq!(value.kind(), Kind::Number);
            value
                .with_number(|n| {
                    assert_eq!(value.signed().ok(), n.parse::<i64>().ok());
                    assert_eq!(value.unsigned().ok(), n.parse::<u64>().ok());
                })
                .expect("numeric view");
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
