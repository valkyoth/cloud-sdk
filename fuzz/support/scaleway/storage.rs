//! S3 key/target equivalence, checksum wire spelling and multipart geometry.
use cloud_sdk_scaleway::{
    endpoint::S3Address,
    identity::{BucketName, ProjectId, Region},
    storage::{
        Action, Checksum, EndpointStorage, Storage, Text,
        access::policy::{Permission, Policy, Principal, Principals, Resource, Statement},
        bucket::Tag,
        multipart::{Checksums, MAX_OBJECT_BYTES, MAX_PART_BYTES, MAX_PARTS, MIN_PART_BYTES, Plan},
        object::{Object, Range, Read, Upload},
    },
    wire::xml::{Field, Limits, Schema, Slot},
};
use core::fmt::Write;

pub fn geometry(length: u64, size: u64) -> bool {
    let valid = (1..=MAX_OBJECT_BYTES).contains(&length)
        && (MIN_PART_BYTES..=MAX_PART_BYTES).contains(&size)
        && length.div_ceil(size) <= u64::from(MAX_PARTS);
    let result = Plan::new(length, size, Checksums::CompositeSha256);
    assert_eq!(result.is_ok(), valid);
    let Ok(plan) = result else { return false };
    assert_eq!(plan.length(), length);
    assert_eq!(plan.part_size(), size);
    assert!(plan.range(0).is_err());
    let mut offset = 0;
    for part in 1..=plan.count() {
        let r = plan.range(part).expect("planned part");
        assert_eq!(r.first, offset);
        assert_eq!(r.length().expect("range"), size.min(length - offset));
        offset = r.last + 1;
    }
    assert_eq!(offset, length);
    assert!(plan.range(plan.count() + 1).is_err());
    true
}

fn target(key: &str) -> String {
    let mut out = String::new();
    for byte in key.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").expect("String writer");
        }
    }
    out
}

fn tagging(storage: Storage<'_>, text: &str) -> bool {
    let Ok(tag) = Tag::new("fixture", text) else {
        return false;
    };
    let Ok(request) = storage.put_bucket_tagging(&[tag]) else {
        return false;
    };
    assert_eq!(request.target(), "/?tagging");
    assert_eq!(request.header("content-type"), Some("application/xml"));
    const ROOT: Field<'static> = Field::record(
        "Tagging",
        &[Field::record(
            "TagSet",
            &[Field::record(
                "Tag",
                &[Field::text("Key"), Field::text("Value")],
            )],
        )],
    );
    let limits = Limits {
        max_bytes: 4096,
        max_elements: 5,
        max_depth: 4,
        max_text_bytes: 1024,
    };
    let schema = Schema::new(
        ROOT,
        Some("http://s3.amazonaws.com/doc/2006-03-01/"),
        limits,
    )
    .expect("tag schema");
    let mut slots = [Slot::EMPTY; 5];
    let mut node = schema
        .parse(request.body(), &mut slots)
        .expect("S3 tag document");
    for name in ["TagSet", "Tag", "Value"] {
        node = node
            .single(name)
            .expect("one occurrence")
            .expect("required element");
    }
    let mut raw = [0xa5; 1024];
    assert!(
        node.value()
            .expect("text")
            .decode(&mut raw)
            .expect("tag value")
            .as_bytes()
            == text.as_bytes()
    );
    assert!(raw.iter().all(|&b| b == 0));
    true
}

fn policy(storage: Storage<'_>, text: &str) -> bool {
    let Some((action, prefix)) = text.split_once(' ') else {
        return false;
    };
    let (Ok(permission), Ok(value)) = (Permission::parse(action), Text::new(prefix)) else {
        return false;
    };
    assert_eq!(permission.token(), action);
    assert_eq!(format!("{value:?}"), "Text([redacted])");
    let user = "22222222-2222-4222-8222-222222222222";
    let statement = Statement {
        sid: None,
        principals: Principals::Scw(vec![Principal::User(Text::new(user).expect("fixture"))]),
        actions: vec![permission],
        resources: vec![Resource::Prefix(value)],
        conditions: vec![],
    };
    let Ok(request) = storage.put_bucket_policy(&Policy {
        id: None,
        statements: vec![statement],
    }) else {
        return false;
    };
    assert_eq!(request.target(), "/?policy");
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert!(request.header("content-md5").is_some());
    let doc: serde_json::Value = serde_json::from_slice(request.body()).expect("policy");
    assert_eq!(
        doc,
        serde_json::json!({"Version":"2023-04-17","Statement":[{
            "Effect":"Allow","Principal":{"SCW":[format!("user_id:{user}")]},
            "Action":[action],"Resource":[format!("fixture-bucket/{prefix}/*")]
        }]})
    );
    true
}

fn checksum(text: &str) -> Option<Checksum> {
    let value = Checksum::from_base64(text).ok()?;
    assert_eq!(value.base64().expect("canonical digest").as_str(), text);
    Some(value)
}

pub fn exercise(data: &[u8]) -> bool {
    let sum = Checksum::of(data);
    let encoded = sum.base64().expect("checksum");
    assert_eq!(Checksum::from_base64(encoded.as_str()), Ok(sum));
    let Ok(text) = core::str::from_utf8(data) else {
        return false;
    };
    if let Some((a, b)) = text.split_once(',')
        && let (Ok(first), Ok(last)) = (a.parse::<u64>(), b.parse::<u64>())
    {
        let range = Range { first, last };
        assert_eq!(
            range.length().ok(),
            last.checked_sub(first).and_then(|v| v.checked_add(1))
        );
        return geometry(first, last);
    }
    // A checksum spelling is also a valid object key. Pin the selected
    // branch without losing the raw key and digest probes for other inputs.
    if let Some(payload) = text.strip_prefix("checksum:") {
        return checksum(payload).is_some();
    }
    let _ = checksum(text);
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111").expect("fixture");
    let bucket = BucketName::new("fixture-bucket").expect("fixture");
    if let Some((tag, payload)) = text.split_once(':')
        && matches!(tag, "tags" | "policy")
    {
        let mut endpoint = EndpointStorage::new();
        let origin = Storage::new(
            project,
            Region::FrPar,
            S3Address::VirtualHosted(bucket),
            &mut endpoint,
        )
        .expect("origin");
        return if tag == "tags" {
            tagging(origin, payload)
        } else {
            policy(origin, payload)
        };
    }
    let Ok(id) = Object::current(text) else {
        return false;
    };
    assert!(text.len() <= 1024 && !text.starts_with('/') && !text.contains("//"));
    assert_eq!(id.key.as_str(), text);
    let key = target(text);
    let mut prepared = false;
    for (address, prefix) in [
        (S3Address::VirtualHosted(bucket), "/"),
        (S3Address::Path(bucket), "/fixture-bucket/"),
    ] {
        let mut endpoint = EndpointStorage::new();
        let storage = Storage::new(project, Region::FrPar, address, &mut endpoint).expect("origin");
        let Ok(route) = storage.route(Action::GetObject, Some(id.key)) else {
            continue;
        };
        let expected = format!("{prefix}{key}");
        assert_eq!(route.as_str(), expected);
        let upload = storage
            .put_object(
                id.key,
                data,
                Upload {
                    sha256: true,
                    ..Default::default()
                },
            )
            .expect("small PUT");
        assert_eq!(upload.target(), expected);
        assert_eq!(upload.header("if-none-match"), Some("*"));
        assert_eq!(
            upload.header("x-amz-checksum-sha256"),
            Some(encoded.as_str())
        );
        assert_eq!(upload.body(), data);
        let version = id.at("v/1+=").expect("opaque version");
        if let Ok(get) = storage.get_object(version, Read::default(), 1024) {
            assert_eq!(get.target(), format!("{expected}?versionId=v%2F1%2B%3D"));
            assert!(get.body().is_empty());
        }
        prepared = true;
    }
    prepared
}

#[test]
fn checksum_seed_pins_the_abc_digest() {
    let seed = include_str!("../../seeds/scaleway_storage/checksum.seed");
    let value = seed
        .trim_end()
        .strip_prefix("checksum:")
        .expect("digest selector");
    assert_eq!(checksum(value), Some(Checksum::of(b"abc")));
}
