//! Generate exact-size values here; never store megabyte files in the corpus.
use super::*;
use cloud_sdk_scaleway::wire::{
    CodecError,
    aws_query::{Query, Service},
    json::decode,
};

#[test]
fn json_tree_and_lexical_budgets() {
    for (n, pass) in [(0, true), (1, false)] {
        let nested = format!("{}0{}", "[".repeat(32 + n), "]".repeat(32 + n));
        let key = format!(r#"{{"{}":1}}"#, "k".repeat(1024 + n));
        let entries = format!("[0{}]", ",0".repeat(8191 + n));
        let digits = "1".repeat(128 + n);
        let exponent = format!("1e{}", "0".repeat(6 + n));
        let fields = (0..512 + n)
            .map(|i| format!(r#""k{i}":1"#))
            .collect::<Vec<_>>()
            .join(",");
        let object = format!("{{{fields}}}");
        let string = format!("\"{}\"", "x".repeat(1_048_576 + n));
        for text in [nested, key, entries, digits, exponent, object, string] {
            let result = decode(text.as_bytes(), text.len());
            if pass {
                assert!(result.is_ok(), "admitted size {}", text.len());
            } else {
                assert_eq!(
                    result.err(),
                    Some(CodecError::Limit),
                    "rejected size {}",
                    text.len()
                );
            }
        }
    }
    let mut body = vec![b' '; 8_388_608];
    body[..2].copy_from_slice(b"{}");
    assert!(decode(&body, usize::MAX).is_ok());
    body.push(b' ');
    assert_eq!(decode(&body, usize::MAX).err(), Some(CodecError::Limit));
}

#[test]
fn scalar_edges_are_exact() {
    use cloud_sdk_scaleway::wire::scalar::{Duration, Timestamp, parse_i64, parse_u64};
    let mut padded = format!("1.{}", "0".repeat(62));
    assert_eq!(parse_i64(&padded), Ok(1));
    padded.push('0');
    assert_eq!(parse_u64(&padded), Err(CodecError::Limit));
    assert_eq!(parse_i64("-9223372036854775808.0"), Ok(i64::MIN));
    assert_eq!(parse_u64("184467440737095516150e-1"), Ok(u64::MAX));
    assert_eq!(
        parse_i64("900719925474099300e-2"),
        Ok(9_007_199_254_740_993)
    );
    assert!(parse_i64("1e2147483647").is_err());
    assert!(parse_u64("1e-2147483648").is_err());
    assert!(Timestamp::parse("9999-12-31T23:59:59-01:00").is_err());
    assert!(Duration::parse("1.0000000001s").is_err());
}

#[test]
fn xml_bounded_leaf_and_structural_truncation() {
    let xml = |n| {
        format!(
            r#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>{}</Name></ListBucketResult>"#,
            "x".repeat(n)
        )
    };
    assert!(xml::exercise(xml(2048).as_bytes()));
    assert!(!xml::exercise(xml(2049).as_bytes()));
    let body = xml(2);
    for end in 0..body.len() {
        assert!(!xml::exercise(&body.as_bytes()[..end]));
    }
    assert!(!xml::exercise(&[b'x'; 16_385]));
}

#[test]
fn query_part_counts_lengths_and_delimiters() {
    let names = (0..4097)
        .map(|n| format!("Fixture{n:04}"))
        .collect::<Vec<_>>();
    let fields = names.iter().map(|s| (s.as_str(), "x")).collect::<Vec<_>>();
    assert!(Query::new(Service::Sns, "Publish", &fields[..4096], 1_000_000).is_ok());
    assert_eq!(
        Query::new(Service::Sns, "Publish", &fields, 1_000_000).err(),
        Some(CodecError::Limit)
    );
    assert!(forms::exercise(&[b'x'; 16_384]));
    assert!(!forms::exercise(&[b'x'; 16_385]));
    for line in [
        b"file\r--scw".as_slice(),
        b"file\n--scw-prefix",
        b"\r\n--scw--",
    ] {
        assert!(!forms::exercise(line));
    }
}

#[test]
fn sse_limits_and_strict_eof() {
    for n in [0, 1] {
        let line = format!("data: {}\n\n", "x".repeat(1018 + n));
        assert_eq!(sse::exercise(line.as_bytes()), n == 0);
        let events = b"data:\r\n\r\n".repeat(64 + n);
        assert_eq!(sse::exercise(&events), n == 0);
        let mut stream = b"data: x\n\n".to_vec();
        stream.resize(16_384 + n, b'\n');
        assert_eq!(sse::exercise(&stream), n == 0);
        let frame = format!(
            "{}{}\n\n",
            format!("data: {}\n", "x".repeat(1017)).repeat(3),
            format_args!("data: {}", "x".repeat(1017 + n))
        );
        assert_eq!(sse::exercise(frame.as_bytes()), n == 0);
    }
    assert!(!sse::exercise(b"data: done\n\ndata: pending\n"));
    assert!(!sse::exercise(b"data: \xff\n\n"));
    assert!(sse::exercise(b"\xef\xbb\xbfid: 42\r\ndata: \xc3\xa9\r\r"));
    let mut limits = sse::LIMITS;
    limits.max_line_bytes = usize::MAX;
    assert_eq!(limits.scratch_bytes(), Err(CodecError::Limit));
}

#[test]
fn identity_cursor_and_key_boundaries() {
    assert!(routes::exercise(&[b'a'; 1024]));
    assert!(!routes::exercise(&[b'a'; 1025]));
    assert!(pages::exercise(&[b'a'; 64]));
    assert!(!pages::exercise(&[b'a'; 65]));
    assert!(storage::exercise(&[b'a'; 1024]));
    assert!(!storage::exercise(&[b'a'; 1025]));
    for value in [
        b"a\nb".as_slice(),
        b"/one",
        b"?next",
        b"a#b",
        b"a\\b",
        b"https://example.invalid",
    ] {
        assert!(!pages::exercise(value));
    }
}

#[test]
fn storage_geometry_uses_no_object_sized_allocations() {
    use cloud_sdk_scaleway::storage::multipart::{
        MAX_OBJECT_BYTES, MAX_PART_BYTES, MAX_PARTS, MIN_PART_BYTES,
    };
    assert!(storage::geometry(MAX_OBJECT_BYTES, MAX_PART_BYTES));
    assert!(storage::geometry(1, MIN_PART_BYTES));
    assert!(!storage::geometry(MAX_OBJECT_BYTES + 1, MAX_PART_BYTES));
    let total = MIN_PART_BYTES * u64::from(MAX_PARTS);
    assert!(storage::geometry(total, MIN_PART_BYTES));
    assert!(!storage::geometry(total + 1, MIN_PART_BYTES));
    assert!(!storage::geometry(u64::MAX, 0));
    assert!(!storage::geometry(1, MAX_PART_BYTES + 1));
}

#[test]
fn signed_chunk_boundary_and_target_cap() {
    for n in [8191, 8192, 8193, 16_384] {
        // Non-target input still serializes the whole body through both writers.
        assert!(!signing::exercise(&vec![0xab; n]));
    }
    let too_long = format!(
        "/{}",
        "a".repeat(cloud_sdk::transport::MAX_REQUEST_TARGET_BYTES)
    );
    assert!(!signing::exercise(too_long.as_bytes()));
}

#[test]
fn registry_manifest_size_and_descriptor_ceiling() {
    use cloud_sdk_scaleway::registry::{
        Error, MAX_DESCRIPTORS, MAX_MANIFEST_BYTES, Manifest, ManifestType,
    };
    let seed = include_str!("../../seeds/scaleway_registry/index.seed");
    let mut bytes = seed.as_bytes().to_vec();
    bytes.resize(MAX_MANIFEST_BYTES, b' ');
    let kind = ManifestType::OciIndex;
    assert!(Manifest::parse(kind, &bytes).is_ok());
    bytes.push(b' ');
    assert_eq!(Manifest::parse(kind, &bytes).err(), Some(Error::Limit));
    let doc: serde_json::Value = serde_json::from_str(seed).expect("fixture");
    let child = doc["manifests"][0].to_string();
    for extra in [0, 1] {
        let entries = vec![child.as_str(); MAX_DESCRIPTORS + extra].join(",");
        let index = format!(r#"{{"schemaVersion":2,"manifests":[{entries}]}}"#);
        let parsed = Manifest::parse(kind, index.as_bytes());
        assert_eq!(parsed.is_ok(), extra == 0);
    }
}

#[test]
fn messaging_response_hard_limit_precedes_xml() {
    use cloud_sdk_scaleway::{
        messaging::{Error, Intent, MAX_RESPONSE_BYTES, Operation, Region, Scope},
        queues::ListQueues,
    };
    let scope = Scope::new(Region::FrPar, "11111111-2222-4333-8444-555555555555").expect("scope");
    let action = ListQueues::ACTION;
    let intent = Intent::new(scope, action, action.effect()).expect("read intent");
    let mut storage = [0xa5; 1024];
    let request = ListQueues { prefix: None }
        .prepare(intent, &mut storage)
        .expect("list");
    let body = vec![b'x'; MAX_RESPONSE_BYTES + 1];
    assert!(matches!(
        request.decode(200, "text/xml", &body),
        Err(Error::Limit)
    ));
    assert!(storage.iter().all(|&b| b == 0));
}
