//! AWS Query POST and caller-storage integration fixtures.
#![cfg(feature = "aws-query")]

use cloud_sdk_scaleway::wire::{
    CodecError,
    aws_query::{CONTENT_TYPE, Query, Service},
};

#[test]
fn sqs_body_is_atomic_exact_and_cleared() -> Result<(), CodecError> {
    let fields = [
        ("MessageAttribute.1.Name", "kind"),
        ("MessageAttribute.1.Value.StringValue", "~*"),
        ("MessageBody", "a +%&=\n\u{e9}"),
    ];
    let expected = concat!(
        "Action=SendMessage&Version=2012-11-05&MessageAttribute.1.Name=kind",
        "&MessageAttribute.1.Value.StringValue=~%2A&MessageBody=a%20%2B%25%26%3D%0A%C3%A9"
    );
    assert_eq!(CONTENT_TYPE, "application/x-www-form-urlencoded");
    let query = Query::new(Service::Sqs, "SendMessage", &fields, expected.len())?;
    assert_eq!(query.encoded_len(), expected.len());
    assert!(!format!("{query:?}").contains("kind"));
    for capacity in 0..expected.len() {
        let mut output = vec![0xAA; capacity];
        assert_eq!(
            query.encode(&mut output).err(),
            Some(CodecError::BufferTooSmall)
        );
        assert!(output.iter().all(|b| *b == 0xAA));
    }
    let mut buffer = [0xAA; 256];
    {
        let encoded = query.encode(&mut buffer)?;
        assert_eq!(encoded.as_str()?, expected);
        assert!(!format!("{encoded:?}").contains("kind"));
    }
    assert_eq!(buffer, [0; 256]);
    assert_eq!(
        Query::new(
            Service::Sqs,
            "SendMessage",
            &fields,
            expected.len().saturating_sub(1)
        )
        .err(),
        Some(CodecError::Limit)
    );
    Ok(())
}

#[test]
fn sns_empty_and_nested_values_are_preserved() -> Result<(), CodecError> {
    let fields = [("Message", ""), ("MessageAttributes.entry.1.Name", "test")];
    let query = Query::new(Service::Sns, "Publish", &fields, 256)?;
    let mut out = [0; 256];
    assert_eq!(
        query.encode(&mut out)?.as_str()?,
        "Action=Publish&Version=2010-03-31&Message=&MessageAttributes.entry.1.Name=test"
    );
    Ok(())
}

#[test]
fn query_rejects_reserved_ambiguous_and_oversize_fields() {
    for name in [
        "Action",
        "version",
        "Action.1",
        "Name&Two",
        "A.01",
        "A.-1",
        "A.0",
        "A.4294967296",
        ".A",
        "",
        "A..B",
        "A.",
        "1",
        "A%2EB",
    ] {
        assert_eq!(
            Query::new(Service::Sns, "Publish", &[(name, "")], 256).err(),
            Some(CodecError::InvalidQuery)
        );
    }
    for action in ["", "&Action=Publish", "Publish\n", "a.b"] {
        assert_eq!(
            Query::new(Service::Sns, action, &[], 256).err(),
            Some(CodecError::InvalidQuery)
        );
    }
    for fields in [[("A", "first"), ("A", "last")], [("B", ""), ("A", "")]] {
        assert_eq!(
            Query::new(Service::Sns, "Publish", &fields, 256).err(),
            Some(CodecError::Duplicate)
        );
    }
    assert_eq!(
        Query::new(Service::Sns, "Publish", &vec![("A", ""); 4097], 256).err(),
        Some(CodecError::Limit)
    );
    assert_eq!(
        Query::new(
            Service::Sns,
            "Publish",
            &[("Message", &" ".repeat(100))],
            256
        )
        .err(),
        Some(CodecError::Limit)
    );
}
