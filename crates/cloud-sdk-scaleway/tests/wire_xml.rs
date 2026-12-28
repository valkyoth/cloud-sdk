//! Schema-checked XML, precise text and buffered request integration fixtures.
#![cfg(feature = "xml")]

use cloud_sdk_scaleway::wire::{
    CodecError,
    scalar::parse_u64,
    xml::{Field, Item, Limits, Occurs, Schema, Slot},
};

const LIMITS: Limits = Limits {
    max_bytes: 4096,
    max_elements: 64,
    max_depth: 8,
    max_text_bytes: 256,
};
const S3: &str = "http://s3.amazonaws.com/doc/2006-03-01/";
const LIST: Field<'static> = Field::record(
    "ListBucketResult",
    &[
        Field::text("Name"),
        Field::record("Contents", &[Field::text("Key"), Field::text("Size")])
            .occurs(Occurs::Repeated),
        Field::text("NextContinuationToken").occurs(Occurs::Optional),
    ],
);

#[test]
fn s3_list_preserves_structure_and_decodes_entities_and_cdata() -> Result<(), CodecError> {
    let source = concat!(
        "\u{feff}<?xml version='1.0' encoding='utf-8'?>\n",
        "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\n",
        "<Name>fixture</Name>\n",
        "<Contents><Key>A&amp;B<![CDATA[<raw>&]]>&#x2603;</Key><Size>9007199254740993</Size></Contents>",
        "<Contents><Size>0</Size><Key/></Contents>\n",
        "</ListBucketResult>\n"
    );
    let mut slots = [Slot::EMPTY; 8];
    let schema = Schema::new(LIST, Some(S3), LIMITS)?;
    let root = schema.parse(source.as_bytes(), &mut slots)?;
    assert_eq!(root.name(), "ListBucketResult");
    assert_eq!(root.children().count(), 3);
    assert!(root.value().is_none());
    assert!(root.single("Key")?.is_none());
    assert!(root.single("NextContinuationToken")?.is_none());
    assert_eq!(root.single("Contents").err(), Some(CodecError::Duplicate));
    let name = root
        .single("Name")?
        .and_then(|n| n.value())
        .ok_or(CodecError::InvalidXml)?;
    assert_eq!(name.plain(), Some("fixture"));
    assert!(!format!("{root:?} {name:?}").contains("fixture"));
    let mut objects = root.children().filter(|n| n.name() == "Contents");
    let first = objects.next().ok_or(CodecError::InvalidXml)?;
    let size = first
        .single("Size")?
        .and_then(|n| n.value())
        .and_then(|v| v.plain())
        .ok_or(CodecError::InvalidXml)?;
    assert_eq!(parse_u64(size)?, 9_007_199_254_740_993);
    let key = first
        .single("Key")?
        .and_then(|n| n.value())
        .ok_or(CodecError::InvalidXml)?;
    assert_eq!(key.plain(), None);
    let decoded = "A&B<raw>&\u{2603}";
    assert_eq!(key.decoded_len(), decoded.len());
    let mut out = [0xAA; 64];
    assert_eq!(key.decode(&mut out)?.as_str()?, decoded);
    assert_eq!(out, [0; 64]);
    let second = objects.next().ok_or(CodecError::InvalidXml)?;
    assert_eq!(
        second
            .single("Key")?
            .and_then(|n| n.value())
            .and_then(|v| v.plain()),
        Some("")
    );
    assert!(objects.next().is_none());
    Ok(())
}

#[test]
fn xml_request_preflights_and_round_trips_exact_text() -> Result<(), CodecError> {
    let schema = Schema::new(LIST, Some(S3), LIMITS)?;
    let items = [
        Item::Start("ListBucketResult"),
        Item::Text("Name", "sample"),
        Item::Start("Contents"),
        Item::Text("Key", "<&>\"'\r\n\u{20ac}"),
        Item::Text("Size", "0"),
        Item::End,
        Item::End,
    ];
    let body = schema.body(&items)?;
    let expected = concat!(
        "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
        "<Name>sample</Name><Contents><Key>&lt;&amp;&gt;&quot;&apos;&#13;\n\u{20ac}</Key>",
        "<Size>0</Size></Contents></ListBucketResult>"
    );
    assert_eq!(body.encoded_len(), expected.len());
    assert!(!format!("{items:?} {body:?}").contains("sample"));
    let mut short = [0xAA; 16];
    assert_eq!(
        body.encode(&mut short).err(),
        Some(CodecError::BufferTooSmall)
    );
    assert_eq!(short, [0xAA; 16]);
    let mut buffer = vec![0xAA; expected.len()];
    {
        let wire = body.encode(&mut buffer)?;
        assert_eq!(wire.as_str()?, expected);
        let mut slots = [Slot::EMPTY; 5];
        let root = schema.parse(wire.as_bytes(), &mut slots)?;
        let object = root.single("Contents")?.ok_or(CodecError::InvalidXml)?;
        let key = object
            .single("Key")?
            .and_then(|n| n.value())
            .ok_or(CodecError::InvalidXml)?;
        let mut decoded = [0; 32];
        assert_eq!(key.decode(&mut decoded)?.as_str()?, "<&>\"'\r\n\u{20ac}");
    }
    assert!(buffer.iter().all(|b| *b == 0));
    Ok(())
}

#[test]
fn rejects_namespace_aliases_attributes_and_root_confusion() -> Result<(), CodecError> {
    let fields = [Field::text("A")];
    let schema = Schema::new(Field::record("R", &fields), Some("urn:r"), LIMITS)?;
    for xml in [
        "<R><A/></R>",
        "<R xmlns='urn:q'><A/></R>",
        "<R xmlns='urn:r' xmlns='urn:r'><A/></R>",
        "<R xmlns='urn:r'><A xmlns=''/></R>",
        "<R xmlns='urn:r'><A xmlns='urn:r'/></R>",
        "<R xmlns='urn:r'><p:A/></R>",
        "<p:R xmlns:p='urn:r'><p:A/></p:R>",
        "<R xmlns='urn:r' xmlns:p='urn:r'><A/></R>",
        "<R xmlns='urn:r'><A attr='a' attr='b'/></R>",
        "<R xmlns='urn:r'><:A/></R>",
        "<R xmlns='urn:r'><A></:A></R>",
        "<:R xmlns='urn:r'><A/></R>",
        "<R :xmlns='urn:r'><A/></R>",
        "<r xmlns='urn:r'><A/></r>",
        "<Error xmlns='urn:r'><A/></Error>",
    ] {
        assert!(
            schema.parse(xml.as_bytes(), &mut [Slot::EMPTY; 8]).is_err(),
            "{xml}"
        );
    }
    for uri in ["", "a&b", "abc\"x", "a b", "http://www.w3.org/2000/xmlns/"] {
        assert!(Schema::new(Field::text("R"), Some(uri), LIMITS).is_err());
    }
    Ok(())
}

#[test]
fn rejects_dtd_entities_invalid_references_and_bad_markup() -> Result<(), CodecError> {
    let schema = Schema::new(Field::text("R"), None, LIMITS)?;
    for xml in [
        "",
        " ",
        "<R",
        "<R>",
        "<R/><R/>",
        "<R></r>",
        "x<R/>",
        "<R/>x",
        "<R><Child/></R>",
        "<R xmlns=''/>",
        "<R><!--hidden--></R>",
        "<R><?pi x?></R>",
        "<?xml version='1.1'?><R/>",
        "<?xml version='1.0' encoding='UTF-16'?><R/>",
        "<!DOCTYPE R><R/>",
        "<!DOCTYPE R SYSTEM 'urn:test'><R/>",
        "<!DOCTYPE R [<!ENTITY x SYSTEM 'urn:blocked'>]><R>&x;</R>",
        "<!DOCTYPE R [<!ENTITY x 'test'>]><R>&x;</R>",
        "<R>&unknown;</R>",
        "<R>&amp</R>",
        "<R>&#0;</R>",
        "<R>&#xD800;</R>",
        "<R>&#1114112;</R>",
        "<R>&#xFFFF;</R>",
        "<R>&#xFFFFFFFF;</R>",
        "<R>&#;</R>",
        "<R>&</R>",
        "<R>\0</R>",
        "<R>]]></R>",
        "<R><![CDATA[not closed</R>",
        "<R>test</R><!--trailing-->",
    ] {
        assert!(
            schema.parse(xml.as_bytes(), &mut [Slot::EMPTY; 8]).is_err(),
            "{xml}"
        );
    }
    assert_eq!(
        schema.parse(b"<R>\xff</R>", &mut [Slot::EMPTY; 1]).err(),
        Some(CodecError::InvalidUtf8)
    );
    let mut slot = [Slot::EMPTY; 1];
    let value = schema
        .parse(b"<R>\rX\r\n&amp;gt;&#13;&#65533;&#xFFFD;</R>", &mut slot)?
        .value()
        .ok_or(CodecError::InvalidXml)?;
    let mut short = [0xAA; 3];
    assert_eq!(
        value.decode(&mut short).err(),
        Some(CodecError::BufferTooSmall)
    );
    assert_eq!(short, [0xAA; 3]);
    let mut decoded = [0; 64];
    assert_eq!(
        value.decode(&mut decoded)?.as_str()?,
        "\nX\n&gt;\r\u{fffd}\u{fffd}"
    );
    Ok(())
}

const GROUP: Field<'static> = Field::record(
    "R",
    &[
        Field::text("One"),
        Field::text("Maybe").occurs(Occurs::Optional),
        Field::text("Many").occurs(Occurs::OneOrMore),
    ],
);

#[test]
fn duplicates_unexpected_and_missing_fields_are_checked_both_ways() -> Result<(), CodecError> {
    let schema = Schema::new(GROUP, None, LIMITS)?;
    for xml in [
        "<R><One/><One/><Many/></R>",
        "<R><Maybe/><One/><Many/><Maybe/></R>",
    ] {
        assert_eq!(
            schema.parse(xml.as_bytes(), &mut [Slot::EMPTY; 8]).err(),
            Some(CodecError::Duplicate)
        );
    }
    for xml in [
        "<R/>",
        "<R><One/></R>",
        "<R><Many/></R>",
        "<R><One/><Many/>mixed</R>",
        "<R><![CDATA[ ]]><One/><Many/></R>",
        "<R><One/><Wrong/><Many/></R>",
    ] {
        assert_eq!(
            schema.parse(xml.as_bytes(), &mut [Slot::EMPTY; 8]).err(),
            Some(CodecError::InvalidXml)
        );
    }
    use Item::{End, Start, Text};
    let duplicate = [
        Start("R"),
        Text("One", ""),
        Text("One", ""),
        Text("Many", ""),
        End,
    ];
    assert_eq!(schema.body(&duplicate).err(), Some(CodecError::Duplicate));
    for items in [
        &[End][..],
        &[Start("R")],
        &[Start("R"), End],
        &[Text("R", "x")],
        &[Start("R"), Start("One"), End, End],
        &[Start("R"), Text("One", "x"), Text("Many", "\0"), End],
        &[
            Start("R"),
            Text("One", ""),
            Text("Many", ""),
            End,
            Start("R"),
            End,
        ],
        &[Start("R"), Text("One/><Other", "x"), End],
    ] {
        assert!(schema.body(items).is_err());
    }
    let ambiguous = [Field::text("A"), Field::text("A")];
    let invalid = Schema::new(Field::record("R", &ambiguous), None, LIMITS)?;
    assert_eq!(
        invalid.parse(b"<R><A/></R>", &mut [Slot::EMPTY; 2]).err(),
        Some(CodecError::Duplicate)
    );
    Ok(())
}

#[test]
fn byte_count_depth_and_decoded_leaf_budgets_are_independent() -> Result<(), CodecError> {
    let input = b"<R><One>ab&amp;</One><Many></Many><Many></Many></R>";
    let items = [
        Item::Start("R"),
        Item::Text("One", "ab&"),
        Item::Text("Many", ""),
        Item::Text("Many", ""),
        Item::End,
    ];
    let exact = Limits {
        max_bytes: input.len(),
        max_depth: 2,
        max_elements: 4,
        max_text_bytes: 3,
    };
    let schema = Schema::new(GROUP, None, exact)?;
    let mut slots = [Slot::EMPTY; 4];
    assert_eq!(schema.parse(input, &mut slots)?.children().count(), 3);
    assert_eq!(schema.body(&items)?.encoded_len(), input.len());
    assert_eq!(
        schema.parse(input, &mut [Slot::EMPTY; 3]).err(),
        Some(CodecError::BufferTooSmall)
    );
    for limits in [
        Limits {
            max_bytes: input.len().saturating_sub(1),
            ..exact
        },
        Limits {
            max_depth: 1,
            ..exact
        },
        Limits {
            max_elements: 3,
            ..exact
        },
        Limits {
            max_text_bytes: 2,
            ..exact
        },
    ] {
        let schema = Schema::new(GROUP, None, limits)?;
        assert_eq!(
            schema.parse(input, &mut slots).err(),
            Some(CodecError::Limit)
        );
        assert_eq!(schema.body(&items).err(), Some(CodecError::Limit));
    }
    Ok(())
}

#[test]
fn deep_records_hit_fixed_stack_cap_even_with_large_caller_limits() -> Result<(), CodecError> {
    static BRANCH: [Field<'static>; 1] = [Field::record("R", &BRANCH).occurs(Occurs::Optional)];
    let limits = Limits {
        max_depth: usize::MAX,
        ..LIMITS
    };
    let schema = Schema::new(Field::record("R", &BRANCH), None, limits)?;
    let input = format!("{}{}", "<R>".repeat(33), "</R>".repeat(33));
    assert_eq!(
        schema.parse(input.as_bytes(), &mut [Slot::EMPTY; 64]).err(),
        Some(CodecError::Limit)
    );
    assert_eq!(
        schema.body(&[Item::Start("R"); 33]).err(),
        Some(CodecError::Limit)
    );
    Ok(())
}
