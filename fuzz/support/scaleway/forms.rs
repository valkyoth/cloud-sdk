//! AWS Query and binary multipart/form-data with independent byte oracles.
use cloud_sdk_scaleway::wire::{
    CodecError,
    aws_query::{Query, Service},
    multipart::{Limits, Multipart, Part},
};
use core::fmt::Write;

fn query(text: &str) -> bool {
    let (name, value) = text.split_once('=').unwrap_or(("MessageBody", text));
    let fields = [(name, value)];
    let Ok(req) = Query::new(Service::Sqs, "SendMessage", &fields, 65536) else {
        return false;
    };
    assert!(Query::new(Service::Sqs, "SendMessage", &[fields[0], fields[0]], 65536).is_err());
    let mut expected = format!("Action=SendMessage&Version=2012-11-05&{name}=");
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            expected.push(char::from(b))
        } else {
            write!(expected, "%{b:02X}").expect("String writer");
        }
    }
    let n = expected.len();
    assert_eq!(req.encoded_len(), n);
    assert_eq!(
        Query::new(Service::Sqs, "SendMessage", &fields, n - 1).err(),
        Some(CodecError::Limit)
    );
    let mut out = vec![0xa5; n + 1];
    assert_eq!(
        req.encode(&mut out[..n - 1]).err(),
        Some(CodecError::BufferTooSmall)
    );
    assert!(out.iter().all(|b| *b == 0xa5));
    assert_eq!(
        req.encode(&mut out).expect("exact body").as_bytes(),
        expected.as_bytes()
    );
    assert!(out.iter().all(|b| *b == 0));
    true
}

pub const LIMITS: Limits = Limits {
    max_parts: 2,
    max_part_bytes: 16_384,
    max_body_bytes: 17_000,
};

fn multipart(data: &[u8]) -> bool {
    let parts = [
        Part::text("model", "sample"),
        Part::file("file", "data.bin", "application/octet-stream", data),
    ];
    let Ok(req) = Multipart::new("scw", &parts, LIMITS) else {
        return false;
    };
    let mut bytes = b"--scw\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nsample\r\n\
        --scw\r\nContent-Disposition: form-data; name=\"file\"; filename=\"data.bin\"\r\n\
        Content-Type: application/octet-stream\r\n\r\n"
        .to_vec();
    bytes.extend_from_slice(data);
    bytes.extend_from_slice(b"\r\n--scw--\r\n");
    let n = bytes.len();
    assert_eq!(req.encoded_len(), n);
    assert_eq!(
        Multipart::new(
            "scw",
            &parts,
            Limits {
                max_body_bytes: n - 1,
                ..LIMITS
            }
        )
        .err(),
        Some(CodecError::Limit)
    );
    let mut out = vec![0xa5; n];
    assert!(req.encode(&mut out[..n - 1]).is_err());
    assert!(out.iter().all(|b| *b == 0xa5));
    assert_eq!(
        req.content_type(&mut out).expect("header").as_bytes(),
        b"multipart/form-data; boundary=scw"
    );
    assert!(out.iter().all(|b| *b == 0));
    assert_eq!(req.encode(&mut out).expect("body").as_bytes(), bytes);
    assert!(out.iter().all(|b| *b == 0));
    true
}

pub fn exercise(data: &[u8]) -> bool {
    let form = multipart(data);
    if let Ok(text) = core::str::from_utf8(data) {
        let field = Part::file("file", text, "image/png", b"x");
        if Multipart::new("scw", &[field], LIMITS).is_ok() {
            assert!(text.is_ascii() && !text.contains(['\n', '\r', '"', '/', '\\']));
        }
        let query = query(text);
        return form && query;
    }
    form
}
