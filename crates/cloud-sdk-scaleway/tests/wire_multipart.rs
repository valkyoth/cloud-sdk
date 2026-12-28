//! Byte-level form-data upload integration fixtures.
#![cfg(feature = "multipart")]

use cloud_sdk_scaleway::wire::{
    CodecError,
    multipart::{Limits, Multipart, Part},
};

const LIMITS: Limits = Limits {
    max_parts: 3,
    max_part_bytes: 64,
    max_body_bytes: 512,
};

#[test]
fn buffered_upload_preserves_binary_and_order_and_clears_storage() -> Result<(), CodecError> {
    let parts = [
        Part::text("model", "voice"),
        Part::file("file", "clip.wav", "audio/wav", b"\0\xff--ab\r\n"),
        Part::text("model", "other"),
    ];
    let body = Multipart::new("ab", &parts, LIMITS)?;
    let expected = b"--ab\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nvoice\r\n\
        --ab\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clip.wav\"\r\n\
        Content-Type: audio/wav\r\n\r\n\0\xff--ab\r\n\r\n\
        --ab\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nother\r\n--ab--\r\n";
    assert_eq!(body.encoded_len(), expected.len());
    assert!(!format!("{body:?} {parts:?}").contains("voice"));
    let mut buffer = [0xAA; 512];
    {
        let header = body.content_type(&mut buffer)?;
        assert_eq!(header.as_str()?, "multipart/form-data; boundary=ab");
    }
    assert_eq!(buffer, [0; 512]);
    {
        let encoded = body.encode(&mut buffer)?;
        assert_eq!(encoded.as_bytes(), expected);
        assert_eq!(encoded.as_str(), Err(CodecError::InvalidUtf8));
        assert!(!format!("{encoded:?}").contains("clip.wav"));
    }
    assert_eq!(buffer, [0; 512]);
    let mut short = vec![0xAA; expected.len().saturating_sub(1)];
    assert_eq!(
        body.encode(&mut short).err(),
        Some(CodecError::BufferTooSmall)
    );
    assert!(short.iter().all(|b| *b == 0xAA));
    Ok(())
}

#[test]
fn multipart_rejects_header_and_delimiter_conflicts() {
    let valid = [Part::text("field", "")];
    for boundary in ["", "a b", "a\r\n", "a=b", "a\"", &"a".repeat(71)] {
        assert_eq!(
            Multipart::new(boundary, &valid, LIMITS).err(),
            Some(CodecError::InvalidMultipart)
        );
    }
    for part in [
        Part::text("n\r\n", ""),
        Part::text("n\"; filename=\"b", ""),
        Part::file("name", "../private", "audio/wav", b""),
        Part::file("name", "clip\\b", "audio/wav", b""),
        Part::file("name", "clip\"", "audio/wav", b""),
        Part::file("name", "clip", "audio/x\r\nX: y", b""),
        Part::file("name", "clip", "audio/a/b", b""),
        Part::file("name", "clip", "audio/", b""),
        Part::text("name", "--ab"),
        Part::text("name", "x\r--ab--"),
        Part::text("name", "x\n--ab123"),
        Part::file("f", "b", "a/b", b"\xff\r\n--ab\r\n"),
    ] {
        assert_eq!(
            Multipart::new("ab", &[part], LIMITS).err(),
            Some(CodecError::InvalidMultipart)
        );
    }
}

#[test]
fn independent_budgets_include_all_framing() -> Result<(), CodecError> {
    let parts = [Part::text("field", "123")];
    let len = Multipart::new("ab", &parts, LIMITS)?.encoded_len();
    for limits in [
        Limits {
            max_body_bytes: len.saturating_sub(1),
            ..LIMITS
        },
        Limits {
            max_part_bytes: 2,
            ..LIMITS
        },
        Limits {
            max_parts: 0,
            ..LIMITS
        },
    ] {
        assert_eq!(
            Multipart::new("ab", &parts, limits).err(),
            Some(CodecError::Limit)
        );
    }
    let limits = Limits {
        max_parts: 1,
        max_part_bytes: 3,
        max_body_bytes: len,
    };
    assert_eq!(Multipart::new("ab", &parts, limits)?.encoded_len(), len);
    assert!(Multipart::new("ab", &[], LIMITS).is_err());
    let boundary = "a".repeat(70);
    let mut header = [0; 100];
    let encoded = Multipart::new(&boundary, &parts, LIMITS)?.content_type(&mut header)?;
    assert_eq!(encoded.as_bytes().len(), 100);
    Ok(())
}
