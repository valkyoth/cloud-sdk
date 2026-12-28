# Scaleway Wire Codecs

[Checkpoint 11](scaleway-commit-plan.md#commit-11---wire-formats-and-bounded-decoding)
provides shared framing and scalar primitives under
[`cloud_sdk_scaleway::wire`](../crates/cloud-sdk-scaleway/src/wire/mod.rs).
A codec does not make an operation supported. The operation must select the
schema, media type, budgets, accepted statuses and service-specific variants.
Never derive a destination, signing policy, permission, retry or successful
result from an unknown field, returned URL, retry hint or HTTP 2xx alone.

## Integration

| Cargo feature | Rust module | Extra dependency |
| --- | --- | --- |
| None | `wire::scalar`, `wire::Variant`, `wire::empty_response` | None |
| `alloc` | `wire::json` | Shared SDK incremental decoder and protected string storage |
| `xml` | `wire::xml` | `xmlparser = "=0.13.6"`, default features off |
| `aws-query` | `wire::aws_query` | None; enable `xml` for XML responses |
| `multipart` | `wire::multipart` | None |
| `sse` | `wire::sse` | None |

All four protocol features are independent. None needs `std`, `alloc`,
Serde, transport or signing. The
[XML tokenizer](https://docs.rs/xmlparser/0.13.6/xmlparser/) has no transitive
dependencies and performs no I/O. It supplies tokens, not schema validation.
The provider enforces the structural checks described below. Dependency
admission is recorded in [the dependency review](SCALEWAY_DEPENDENCIES.md).

## Protected JSON

`wire::json::decode(bytes, maximum)` accepts exactly one complete document.
The byte ceiling may be lowered below 8 MiB. The decoder allows at most
32 nested containers, 32,768 values, 8,192 array entries, 512 fields per
object, 1,024 bytes per name, 1 MiB per string and 128-byte numbers. Core
token and exponent limits also apply. Duplicate keys are checked after
escape decoding. An exhausted bound is different from an allocation error.

`get` preserves absent vs. explicit null, `visit_fields` lends names just
for the callback, and `with_text` and `with_number` inspect cleanup-owned
values. `signed` and `unsigned` require integer notation. An operation that
admits ProtoJSON decimal or exponent forms instead selects the explicit
scalar reader. No numeric inspection requires an intermediate float.
The decoded document never authorizes a request. Callers remain responsible
for the original input and copies made inside callbacks.

## Storage And Errors

- `CodecError` contains only classifications, with static `Display`, no
  payload-bearing source and no underlying parser diagnostics. Do not attach
  the raw input when mapping these failures to provider errors.
- Inputs are immutable borrowed bytes or UTF-8. Credentials and sensitive
  source buffers stay under the consumer's cleanup policy. Do not log them,
  decoded text, unknown tokens, event IDs, file data or encoded bodies.
- Request constructors validate and measure an immutable snapshot. Reserve
  its exact `encoded_len()` fallibly or use fixed storage. `encode(&mut buf)`
  uses the SDK's transactional `SnapshotEncoder`. Short buffers stay unchanged.
  A successful `Encoded` exposes only `as_bytes()` or checked `as_str()?`;
  its spare tail is cleared and the full supplied slice is cleared on drop.
  Keep it alive through signing and transfer; a consumer making copies is
  responsible for those copies. No shared codec allocates a fallback buffer.
- For an operation requiring no body, call `empty_response(bytes)`. Only zero
  bytes pass. `Variant::parse(token, known, max_bytes)` matches the exact
  operation-provided table; an unknown nonempty, non-whitespace token remains
  borrowed as `Variant::Unknown`. Treat that branch as observational only.

## Exact Scalars

Use the [scalar helpers](../crates/cloud-sdk-scaleway/src/wire/scalar/mod.rs)
after the operation's bounded JSON parser has selected the input type and
unquoted a string. Never send these values through a floating-point number.
The helpers do not relax an operation's distinction between numbers and strings.

- `parse_i32`, `parse_u32`, `parse_i64`, `parse_u64` accept exact, in-range
  integer lexemes. The magnitude spelling is limited to 64 bytes, the
  exponent to a signed 32-bit integer. Integer-valued decimal fractions and
  exponents are supported. Whitespace, leading plus, integer zero-padding,
  negative unsigned values, fractional residue and overflow are rejected.
  Format canonical quoted fields with `encode_i64(v)?.as_str()` or
  `encode_u64(v)?.as_str()` **inside** the JSON string writer.
- `Money::parse(currency_code, units_str, nanos)` and
  `Money::new(currency_code, units_i64, nanos)` require three uppercase ASCII
  letters and signed nanos from -999999999 to 999999999. Nonzero units and
  nanos cannot have opposite signs. Zero units can have either sign of nanos.
  The service checks its allowed ISO currencies. Read the fields through
  `currency_code()`, `units()`, `nanos()`. No rounding or conversion occurs.
- `Duration::parse` accepts `[-]digits[.1-9 digits]s` without whole-part
  zero-padding. `Duration::new(seconds, nanos)` checks signed nanos and the
  inclusive +/-315576000000 seconds range. Negative subsecond values have
  zero seconds and negative nanos.
- `Timestamp::parse` accepts calendar-valid `YYYY-MM-DDTHH:MM:SS[.fraction]`
  with `Z` or `+/-HH:MM`; no local time, leap seconds, year zero, or rounding.
  The neutral `AsyncResourceTimestamp` validates the local calendar. Both the
  input and offset-adjusted UTC instant must be in years 0001 through 9999.
  `Timestamp::new(seconds, nanos)` uses floor Unix seconds and nonnegative
  nanos below one billion. Both temporal types expose `seconds()`, `nanos()`
  and `encode()?`. Output uses 0, 3, 6 or 9 fractional digits and UTC for
  timestamps. The stack-owned `Text` result clears its buffer on drop.

References: [Scaleway billing money](https://www.scaleway.com/en/developers/api/billing/),
[ProtoJSON](https://protobuf.dev/programming-guides/json/),
[protobuf well-known types](https://protobuf.dev/reference/protobuf/google.protobuf/).
See the [scalar tests](../crates/cloud-sdk-scaleway/tests/wire_scalar.rs).

## XML

Use [`xml::Schema`](../crates/cloud-sdk-scaleway/src/wire/xml/mod.rs) in both
directions. Supply an operation-specific vocabulary, not a local-name search.
For example, this is a **fixture subset**, not a complete list operation:

```rust
use cloud_sdk_scaleway::wire::xml::{Field, Limits, Occurs, Schema, Slot};

const ROOT: Field<'static> = Field::record("ListBucketResult", &[
    Field::text("Name"),
    Field::record("Contents", &[Field::text("Key")]).occurs(Occurs::Repeated),
]);
fn main() -> Result<(), cloud_sdk_scaleway::wire::CodecError> {
    let input = br#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
        <Name>example</Name><Contents><Key>readme</Key></Contents>
    </ListBucketResult>"#;
    let limits = Limits {
        max_bytes: 4096, max_depth: 3, max_elements: 16, max_text_bytes: 512,
    };
    let schema = Schema::new(ROOT, Some("http://s3.amazonaws.com/doc/2006-03-01/"), limits)?;
    let mut slots = [Slot::EMPTY; 16];
    let root = schema.parse(input, &mut slots)?;
    let name = root.single("Name")?.and_then(|e| e.value());
    let objects = root.children().filter(|e| e.name() == "Contents");
    assert!(name.is_some());
    assert_eq!(objects.count(), 1);
    Ok(())
}
```

- A record contains only declared children and XML whitespace, in any order.
  Each child is required once unless declared `Optional`, `Repeated` (zero or
  more), or `OneOrMore`. Duplicates are tracked per parent. A service still
  enforces list-specific limits, order constraints and cross-field invariants.
- Use one `Slot::EMPTY` per element, including the root. The index borrows
  input and never copies text. Parsing validates the entire document before
  exposing any element. `children()` traverses direct children in wire order;
  `single(name)?` rejects multiple matches even on a list. A leaf has a
  `Value`, including for empty text. Use `plain()` when available; otherwise
  reserve `decoded_len()` and use `decode(&mut buf)?.as_str()?`.
- UTF-8 XML 1.0, optional declaration and BOM, one root, exact unprefixed
  names, and an exact default namespace on the root only. `None` requires no
  namespace declaration. CDATA, the five predefined entities and valid
  numeric references are supported. Literal CR and CRLF become LF; a CR
  character reference remains CR. No DTD, external/custom entities, prefixed
  or rebound names, arbitrary attributes, comments or processing instructions.
- Hard bounds: SDK `LARGE_BODY_BYTES` (8 MiB), depth 32 counting the root,
  64 named fields per record, 128 ASCII bytes per element name. The caller
  supplies tighter wire, element, depth and decoded-leaf budgets. A short
  index fails with `BufferTooSmall`. No recursive tree allocation occurs.
- For requests, call `schema.body(&items)?` with `Item::Start(name)`,
  `Item::Text(name, raw_value)` and `Item::End`, including the root. The
  writer closes the current validated name, escapes text, preserves CR as
  a numeric reference and inserts the selected namespace once.
- Select an error schema explicitly where the service can return an XML error
  even with HTTP success. Do not ignore a binding mismatch or fall back to
  namespace stripping. Additional attribute vocabularies, such as a typed
  grantee, need an explicit reviewed extension before the owning operation.

References: [S3 listing envelope](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html),
[XML 1.0](https://www.w3.org/TR/xml/).
See [XML fixtures](../crates/cloud-sdk-scaleway/tests/wire_xml.rs).

## AWS Query

Construct `aws_query::Query::new(service, action, &fields, max_bytes)?` for
a POST. `Service::Sqs` selects `2012-11-05`; `Service::Sns` selects
`2010-03-31`. The output starts with `Action` and `Version`. Pass raw
`(&str, &str)` pairs with unique, strictly increasing ASCII names. Use dotted
paths such as `MessageAttribute.1.Name` and `MessageAttributes.entry.1.Name`.
Numeric segments are positive unpadded u32 values. Sort their **spellings**
lexicographically: `.10` precedes `.2`. Action and Version roots are reserved.
The action is limited to 128 bytes, field names to 256, parameter count to
4096 and the encoded body to the smaller of the caller cap and 8 MiB.

Use `aws_query::CONTENT_TYPE`, the measured Content-Length and the exact
encoded bytes. RFC 3986 escaping means space becomes `%20`, not `+`. The
writer neither signs requests nor authorizes arbitrary fields. Select the
matching XML success/error envelope separately.

References: [Smithy AWS Query](https://smithy.io/2.0/aws/protocols/aws-query-protocol.html),
[SQS](https://docs.aws.amazon.com/AWSSimpleQueueService/latest/SQSDeveloperGuide/sqs-making-api-requests-xml.html),
[SNS](https://docs.aws.amazon.com/sns/latest/api/API_Publish.html).
See [Query fixtures](../crates/cloud-sdk-scaleway/tests/wire_aws_query.rs).

## Multipart Form Data

Use `multipart::Multipart::new(boundary, &parts, limits)?` with
`Part::text(name, raw_text)` or `Part::file(name, filename, media_type, bytes)`.
The writer preserves order, repeated names and payload bytes. Set
`max_parts` (hard cap 1024), `max_part_bytes` and `max_body_bytes` independently.
Pass a nonempty form and a caller-selected boundary of 1-70 ASCII letters,
digits, dots, underscores or hyphens. Metadata is deliberately restricted:

- Field names: same alphabet plus brackets, up to 128 bytes.
- Filenames: boundary alphabet, no leading dot, up to 255 bytes. Pass a
  public basename, never a path. Media types are bare type/subtype tokens
  with no parameters, up to 127 bytes.
- A line beginning with `--` followed by the boundary rejects the form,
  including payload start, bare CR/LF and longer delimiter prefixes.
  The caller may choose another boundary before preparing the request.

Write the matching `content_type(&mut header)?` (100 bytes suffice) and
`encode(&mut bytes)?` to separate buffers. Use the measured Content-Length.
This is buffered HTTP form data, not S3 multipart transfer or a file reader.
See [RFC 7578](https://www.rfc-editor.org/rfc/rfc7578),
[RFC 2046](https://www.rfc-editor.org/rfc/rfc2046) and
[upload fixtures](../crates/cloud-sdk-scaleway/tests/wire_multipart.rs).

## Server-Sent Events

Set `sse::Limits` and reserve `limits.scratch_bytes()?` bytes: three line
buffers plus one event buffer, with checked arithmetic. Construct one
`sse::Decoder::new(&mut scratch, limits)?` per stream. For **each** transport
chunk, repeatedly call `next_event(&mut remaining)?` until it returns
`None`. Each `Some(event)` borrows the decoder and leaves unread bytes with
the caller. Process the event before asking for another. Finally call
`finish()?`; errors and finalization permanently close this decoder.
Dropping the decoder clears all supplied scratch bytes.

- Handles split UTF-8, an optional leading BOM, CR, LF and CRLF, including
  across chunks. Malformed UTF-8 is an error even in ignored fields.
- A blank line dispatches only if at least one data line was present.
  Data joins with LF. `event` defaults to `message`; `last_event_id` persists
  across events, resets on an empty ID and ignores IDs containing NUL.
  `retry_millis()` reports a decimal u64 hint only. Overflow is an error.
- Line budgets exclude terminators. Frame budgets include comments, ignored
  fields and one normalized terminator per nonblank line. Dispatched events
  and raw stream bytes have independent caps. Raw bytes include all CRLF
  bytes and empty separators. Drain any LF left after a dispatching CR.
- Incomplete lines or fields without a blank separator fail at EOF. A complete
  frame is not a successful stream: the service checks event types, typed
  data, error and terminal markers, cancellation, timeout, usage and any
  output after completion. No reconnection is automatic.

See the [HTML event stream standard](https://html.spec.whatwg.org/multipage/server-sent-events.html),
[SSE fixtures](../crates/cloud-sdk-scaleway/tests/wire_sse.rs) and
[boundary sweeps](../crates/cloud-sdk-scaleway/tests/wire_properties.rs).

## Verification And Scope

Run `cargo test -p cloud-sdk-scaleway --no-default-features` for scalar and
response helpers and `cargo test -p cloud-sdk-scaleway --no-default-features
--features xml,aws-query,multipart,sse` for all wire fixtures and executable
Rustdoc examples. Also check each feature alone and the no-allocator
combination on a bare-metal target. JSON schema generation, bounded JSON
decoding, transport integration and product-specific semantics are separate.
Binary protobuf and compressed telemetry shapes require separate admission
and bounded integration at their telemetry checkpoint.
