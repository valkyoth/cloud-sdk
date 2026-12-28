//! External consumers of the bounded, protected JSON document.
#![cfg(feature = "alloc")]

use cloud_sdk_scaleway::wire::{
    CodecError as Error,
    json::{Kind, decode},
};

#[test]
fn values_preserve_presence_order_null_and_exact_numbers() -> Result<(), Error> {
    let wire = br#"{"a":[true,null,"escaped\ntext"],"b":18446744073709551615,"c":-9223372036854775808,"d":1.234567890123456789e-9}"#;
    let doc = decode(wire, wire.len())?;
    assert_eq!(doc.kind(), Kind::Object);
    assert!(doc.get("z")?.is_none());
    assert_eq!(doc.required("z").err(), Some(Error::InvalidJson));
    let arr = doc.required("a")?.array()?;
    let [yes, null, value] = arr else {
        return Err(Error::InvalidJson);
    };
    assert!(yes.boolean()?);
    assert_eq!(null.kind(), Kind::Null);
    assert!(value.with_text(|s| s == "escaped\ntext")?);
    assert_eq!(doc.required("b")?.unsigned()?, u64::MAX);
    assert_eq!(doc.required("c")?.signed()?, i64::MIN);
    assert!(
        doc.required("d")?
            .with_number(|s| s == "1.234567890123456789e-9")?
    );
    let mut keys = String::new();
    doc.visit_fields(|name, _| {
        keys.push_str(name);
        Ok(())
    })?;
    assert_eq!(keys, "abcd");
    assert_eq!(format!("{doc:?}"), "Value([redacted])");
    let mut seen = 0u8;
    assert_eq!(
        doc.visit_fields(|_, _| {
            seen = seen.saturating_add(1);
            Err(Error::Truncated)
        }),
        Err(Error::Truncated)
    );
    assert_eq!(seen, 1);
    Ok(())
}

#[test]
fn nested_aliases_duplicates_incomplete_and_trailing_documents_fail_closed() {
    for wire in [r#"{"a":1,"\u0061":2}"#, r#"[{"b":{"a":1,"a":null}}]"#] {
        assert_eq!(
            decode(wire.as_bytes(), wire.len()).err(),
            Some(Error::Duplicate)
        );
    }
    let wire = br#"{"a":[1,2,"secret","\uD83C\uDF0D"]}"#;
    for len in 0..wire.len() {
        let Some(prefix) = wire.get(..len) else {
            unreachable!("prefix in bounds");
        };
        assert!(decode(prefix, wire.len()).is_err());
    }
    assert!(decode(wire, wire.len()).is_ok());
    for bytes in [
        b"null true".as_slice(),
        b"\"\xff\"",
        b"01",
        b"1e999999999",
        br#""\uD800""#,
    ] {
        assert!(decode(bytes, bytes.len()).is_err());
    }
}

#[test]
fn no_scalar_coercion_or_numeric_overflow() -> Result<(), Error> {
    for (wire, expected) in [("1.0", 1), ("1e2", 100)] {
        let node = decode(wire.as_bytes(), wire.len())?;
        assert!(node.signed().is_err());
        assert_eq!(
            node.with_number(cloud_sdk_scaleway::wire::scalar::parse_u64)??,
            expected
        );
    }
    for input in [
        "1.0",
        "1e2",
        "18446744073709551616",
        "-1",
        r#""1""#,
        "false",
        "null",
    ] {
        let node = decode(input.as_bytes(), 64)?;
        assert!(node.unsigned().is_err());
        assert!(node.array().is_err());
        assert!(node.get("zero").is_err());
        assert!(node.visit_fields(|_, _| Ok(())).is_err());
    }
    assert!(decode(b"9223372036854775808", 80)?.signed().is_err());
    assert!(decode(b"null", 4)?.with_text(str::len).is_err());
    assert!(decode(b"0", 1)?.boolean().is_err());
    Ok(())
}

#[test]
fn structural_and_input_limits_are_exercised() {
    assert_eq!(decode(b"null", 3).err(), Some(Error::Limit));
    assert_eq!(decode(b"", 0).err(), Some(Error::Limit));
    for (good, bad) in [
        (
            format!("{}{}", "[".repeat(32), "]".repeat(32)),
            format!("{}{}", "[".repeat(33), "]".repeat(33)),
        ),
        (
            format!("[{}0]", "0,".repeat(8191)),
            format!("[{}0]", "0,".repeat(8192)),
        ),
        (
            format!(r#"{{"{}":0}}"#, "x".repeat(1024)),
            format!(r#"{{"{}":0}}"#, "x".repeat(1025)),
        ),
    ] {
        assert!(decode(good.as_bytes(), good.len()).is_ok());
        assert_eq!(decode(bad.as_bytes(), bad.len()).err(), Some(Error::Limit));
    }
}
