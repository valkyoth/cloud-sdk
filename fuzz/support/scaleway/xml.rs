//! Exercise both source XML and escaping untrusted leaf data as text.
use cloud_sdk_scaleway::wire::{
    CodecError,
    xml::{Field, Item, Limits, Occurs, Schema, Slot, Value},
};

const ROOT: Field<'static> = Field::record(
    "ListBucketResult",
    &[
        Field::text("Name"),
        Field::record("Contents", &[Field::text("Key"), Field::text("Size")])
            .occurs(Occurs::Repeated),
        Field::text("NextContinuationToken").occurs(Occurs::Optional),
    ],
);
const LIMITS: Limits = Limits {
    max_bytes: 16_384,
    max_elements: 64,
    max_depth: 3,
    max_text_bytes: 2048,
};
const NS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

fn observe(leaf: Value<'_>) -> String {
    let n = leaf.decoded_len();
    assert!(n <= LIMITS.max_text_bytes);
    let mut buffer = vec![0xa5; n + 1];
    if n > 0 {
        assert_eq!(
            leaf.decode(&mut buffer[..n - 1]).err(),
            Some(CodecError::BufferTooSmall)
        );
        assert!(buffer.iter().all(|b| *b == 0xa5));
    }
    let text = leaf
        .decode(&mut buffer)
        .expect("checked text")
        .as_str()
        .expect("UTF-8")
        .to_owned();
    assert_eq!(text.len(), n);
    if let Some(plain) = leaf.plain() {
        assert_eq!(plain, text);
    }
    assert!(buffer.iter().all(|b| *b == 0));
    text
}

fn write(text: &str) {
    let schema = Schema::new(ROOT, Some(NS), LIMITS).expect("fixed binding");
    let items = [
        Item::Start("ListBucketResult"),
        Item::Text("Name", text),
        Item::End,
    ];
    let Ok(body) = schema.body(&items) else {
        return;
    };
    let n = body.encoded_len();
    let mut out = vec![0xa5; n];
    assert_eq!(
        body.encode(&mut out[..n - 1]).err(),
        Some(CodecError::BufferTooSmall)
    );
    assert!(out.iter().all(|b| *b == 0xa5));
    {
        let encoded = body.encode(&mut out).expect("exact buffer");
        let mut slots = [Slot::EMPTY; 2];
        let root = schema
            .parse(encoded.as_bytes(), &mut slots)
            .expect("writer/reader agreement");
        assert_eq!(root.children().count(), 1);
        let name = root
            .single("Name")
            .expect("field")
            .and_then(|v| v.value())
            .expect("name");
        assert_eq!(observe(name), text);
    }
    assert!(out.iter().all(|b| *b == 0));
}

pub fn exercise(data: &[u8]) -> bool {
    if let Ok(text) = core::str::from_utf8(data) {
        write(text);
    }
    let schema = Schema::new(ROOT, Some(NS), LIMITS).expect("fixed binding");
    let mut slots = [Slot::EMPTY; 64];
    let Ok(root) = schema.parse(data, &mut slots) else {
        return false;
    };
    assert_eq!(root.name(), "ListBucketResult");
    assert!(root.single("Name").expect("singleton").is_some());
    let mut used = 1;
    for child in root.children() {
        used += 1;
        if let Some(value) = child.value() {
            observe(value);
        } else {
            assert_eq!(child.name(), "Contents");
            assert_eq!(child.children().count(), 2);
            for leaf in child.children() {
                used += 1;
                observe(leaf.value().expect("leaf"));
            }
        }
    }
    assert!(used <= 64);
    assert!(schema.parse(data, &mut slots[..used - 1]).is_err());
    true
}
