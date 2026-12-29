# Serde Dependency Admission

Status: Serde is optional for Hetzner. The JSON adapter is development-only.

Checked: 2026-12-29.

## Packages

| Package | Version | Scope | License | Default features |
| --- | --- | --- | --- | --- |
| `serde` | `1.0.230` | optional normal dependency | MIT OR Apache-2.0 | disabled |
| `serde_json` | `1.0.157` | example and test parser only | MIT OR Apache-2.0 | disabled; `alloc` only |
| `cloud-sdk-sanitization` | `1.2.0` | mandatory cleanup plus bounded fallible protected-string growth | MIT OR Apache-2.0 | disabled; `alloc` only |
| `sanitization` | `2.2.2` | transitive volatile byte cleanup | MIT OR Apache-2.0 | disabled |

Serde and serde_json are sourced from crates.io and maintained by the Serde
project at <https://github.com/serde-rs/serde> and
<https://github.com/serde-rs/json>.

## Feature Policy

The provider's `serde` feature enables its existing `alloc` boundary, Serde's
`alloc` and `derive` features, and the first-party sanitization crate's `alloc`
storage. Applications choose their own serializer for request/envelope APIs.
None enables `std`. With default features the Hetzner provider uses only the
core and its [default dependencies](../README.md#trust-dashboard), without
Serde or a JSON parser dependency.

Checked response admission uses a private direct parser because serde_json's
escaped-string scratch allocation cannot be inspected or cleared. The parser
decodes escaped and unescaped JSON string values directly into
volatile-clearing `SecretString`. A shared 65,536-node budget plus
per-container, depth, string-size, and wire-size limits bounds aggregate
allocation before resource conversion. Duplicate keys and trailing documents
are rejected. Only validated provider-owned models cross the public boundary.
Source-locked secrets and redacted provider/action errors move from the private
tree into checked response models without another plaintext allocation and
remain available only through closure-scoped UTF-8 access.

Incremental parser keys and numbers use the facade's bounded fallible growth;
frames and sorted duplicate-key stores reserve fallibly. Parser-owned
allocation failure is a payload-free decoder error.

## Transitive Surface

The derive feature adds build-time proc-macro dependencies `serde_derive`,
`proc-macro2`, `quote`, `syn 3`, and `unicode-ident`. For tests, serde_json adds `itoa`,
`memchr`, and `zmij`. The private parser tree uses `alloc::collections` and
introduces no additional dependency. The sanitization boundary reuses the
already admitted `sanitization` crate. `cargo deny`, `cargo audit`, locked
versions, and the workspace MSRV matrix cover the complete optional graph.
The all-feature workspace retains compile-time `syn 2.0.119` through AWS-LC
bindgen and platform macros, so Cargo Deny has one exact older-line exception;
neither parser line enters a runtime path.

## Security Decision

Blanket derives are not applied to validated request structs. Only a checked
`RrsetRequestBody` wrapper implements complete request-body serialization, so
path selectors are omitted and a conservative 1 MiB JSON upper bound is
checked before serialization. Response-only action and error envelopes use
private wire structs and validate nonzero IDs, action status, progress, and
control bytes after parsing. `ResponseBytes` caps raw parser input at 8 MiB,
and action resource arrays and interpreted text have independent model bounds.

Known and unknown response fields first pass the duplicate-rejecting bounded
JSON admission layer. Every value consumes the shared aggregate node budget,
including values in unknown subtrees. The source-locked operation table then
requires the exact success status, envelope family, root key, and required
top-level fields. Unknown response fields are ignored only after bounded
admission and are never exposed without model validation. Requests are emitted
from closed SDK types and never deserialize around validation constructors.

Decoded display text rejects Unicode control, bidi-override, isolate,
zero-width, word-joining, and BOM-formatting characters. All parsed JSON string
values, including escaped values, enter volatile-clearing owned storage without
an ordinary decoded heap scratch copy before duplicate, trailing-document,
required-field, or resource/action validation can fail. Composite secrets,
zonefiles, and redacted error messages move that same allocation into their
public sensitive wrappers. Caller-owned transport response storage is admitted
through `ResponseBuffer` and cleared by the mandatory core primitive before
transport use and when the cleanup-owning guard drops. The same guard owns the
direct parser scratch storage.

## Alternatives Considered

- Hand-written JSON for every body would duplicate a mature escaping engine
  and increase parser and serializer review surface.
- serde_json checked-response parsing was rejected because escaped strings use
  an inaccessible ordinary heap scratch allocation that cannot be cleared.
- Blanket `Serialize` and `Deserialize` derives would produce incorrect body
  shapes and permit deserialization around validation constructors.
- A separate provider-specific Serde crate would violate the one-crate-per-
  provider policy and multiply packages for future providers.

## Automated Enforcement

`scripts/check_serde_boundary.sh` verifies that the default graph stays free of
Serde, the optional graph uses no Serde or sanitization `std`, and serde_json
is present only as an alloc-only development dependency. It also runs focused
fixtures. It runs from `scripts/checks.sh` and the current release
gate. Provider package verification also compiles the packaged tarball with
`serde` enabled.
