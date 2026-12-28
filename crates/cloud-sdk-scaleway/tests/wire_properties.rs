//! Deterministic boundary and chunking sweeps for the public codecs.

use cloud_sdk_scaleway::wire::{
    CodecError,
    scalar::{Timestamp, parse_i32, parse_i64, parse_u32, parse_u64},
};

#[test]
fn integer_widths_check_after_exact_decimal_rescaling() -> Result<(), CodecError> {
    assert_eq!(parse_i32("-2147483648")?, i32::MIN);
    assert_eq!(parse_i32("214748364700e-2")?, i32::MAX);
    assert_eq!(parse_u32("4.294967295e9")?, u32::MAX);
    for value in ["2147483648", "-2147483649", "2.147483648e9"] {
        assert_eq!(parse_i32(value), Err(CodecError::InvalidInteger));
    }
    for value in ["-1", "4294967296", "42949672950001e-4"] {
        assert_eq!(parse_u32(value), Err(CodecError::InvalidInteger));
    }
    for zeros in 0..=32 {
        let padding = "0".repeat(zeros);
        for value in [i64::MIN, -9_007_199_254_740_993, 1, i64::MAX] {
            let lexeme = format!("{value}{padding}e-{zeros}");
            assert_eq!(parse_i64(&lexeme)?, value);
        }
        let max = format!("{}{padding}e-{zeros}", u64::MAX);
        assert_eq!(parse_u64(&max)?, u64::MAX);
    }
    Ok(())
}

#[test]
fn all_year_starts_and_preceding_nanoseconds() -> Result<(), CodecError> {
    for year in 1_u32..=9999 {
        let time = format!("{year:04}-01-01T00:00:00Z");
        let timestamp = Timestamp::parse(&time)?;
        assert_eq!(timestamp.encode()?.as_str(), time);
        let before = timestamp
            .seconds()
            .checked_sub(1)
            .ok_or(CodecError::InvalidTimestamp)?;
        if year == 1 {
            assert_eq!(
                Timestamp::new(before, 999_999_999),
                Err(CodecError::InvalidTimestamp)
            );
        } else {
            let previous = year.checked_sub(1).ok_or(CodecError::InvalidTimestamp)?;
            let end = format!("{previous:04}-12-31T23:59:59.999999999Z");
            let last = Timestamp::new(before, 999_999_999)?;
            assert_eq!(last.encode()?.as_str(), end);
            assert_eq!(Timestamp::parse(&end)?, last);
        }
    }
    Ok(())
}

#[cfg(feature = "xml")]
#[test]
fn xml_character_domain_round_trip_and_all_truncated_prefixes() -> Result<(), CodecError> {
    use cloud_sdk_scaleway::wire::xml::{Field, Item, Limits, MAX_DOCUMENT_BYTES, Schema, Slot};

    let limits = Limits {
        max_bytes: usize::MAX,
        max_text_bytes: 32,
        max_depth: 1,
        max_elements: 1,
    };
    let schema = Schema::new(Field::text("R"), None, limits)?;
    let oversized = vec![b' '; MAX_DOCUMENT_BYTES.saturating_add(1)];
    assert_eq!(
        schema.parse(&oversized, &mut [Slot::EMPTY]).err(),
        Some(CodecError::Limit)
    );
    for code in (0..=255).chain([0x2603, 0xd7ff, 0xe000, 0xfffd, 0xfffe, 0xffff, 0x10ffff]) {
        let ch = char::from_u32(code).ok_or(CodecError::InvalidUtf8)?;
        let value = format!("a{ch}z");
        let items = [Item::Text("R", &value)];
        let body = schema.body(&items);
        if (code < 32 && !matches!(code, 9 | 10 | 13)) || matches!(code, 0xfffe | 0xffff) {
            assert_eq!(body.err(), Some(CodecError::InvalidXml));
            continue;
        }
        let mut output = [0; 64];
        let encoded = body?.encode(&mut output)?;
        let bytes = encoded.as_bytes();
        for len in 0..bytes.len() {
            let prefix = bytes.get(..len).ok_or(CodecError::Limit)?;
            assert!(schema.parse(prefix, &mut [Slot::EMPTY]).is_err());
        }
        let mut slots = [Slot::EMPTY];
        let leaf = schema
            .parse(bytes, &mut slots)?
            .value()
            .ok_or(CodecError::InvalidXml)?;
        assert_eq!(leaf.decode(&mut [0; 32])?.as_str()?, value);
    }
    Ok(())
}

#[cfg(feature = "sse")]
#[test]
fn sse_byte_values_do_not_change_meaning_with_chunk_size() {
    use cloud_sdk_scaleway::wire::sse::{Decoder, Limits};

    fn collect(bytes: &[u8], size: usize) -> Result<Vec<String>, CodecError> {
        let limits = Limits {
            max_line_bytes: 32,
            max_event_bytes: 64,
            max_events: 2,
            max_stream_bytes: 96,
        };
        let mut storage = [0; 160];
        let mut stream = Decoder::new(&mut storage, limits)?;
        let mut result = Vec::new();
        for mut chunk in bytes.chunks(size) {
            while let Some(event) = stream.next_event(&mut chunk)? {
                result.push(event.data.to_owned());
            }
            assert!(chunk.is_empty());
        }
        stream.finish()?;
        Ok(result)
    }

    for byte in 0..=255 {
        let mut input = b"data:a".to_vec();
        input.push(byte);
        input.extend_from_slice(b"b\r\ndata:c\n\n");
        let expected = match byte {
            b'\r' | b'\n' => Ok(vec!["a\nc".to_owned()]),
            0..=127 => Ok(vec![format!("a{}b\nc", char::from(byte))]),
            _ => Err(CodecError::InvalidUtf8),
        };
        for size in [1, 2, 5, input.len()] {
            assert_eq!(collect(&input, size), expected);
        }
    }
}
