# Scaleway offline codec qualification

C78 adds 16 correctness targets to the non-published [fuzz package](../fuzz/Cargo.toml).
They call public SDK contracts with synthetic, bounded data. They do not use
the environment, a credential loader, a clock, DNS, a native adapter, a socket
or a remote provider. The control target uses the workspace testkit's in-memory
transport. Signing uses the same fixed inert labels, time and checked-in
[reference vectors](../crates/cloud-sdk-scaleway/src/signing/tests/vectors.txt)
as C9. There is no independent cryptographic implementation in this package.

The source of truth for target order and paths is the
[reviewed inventory](../scripts/check_fuzz_inventory.py). Provider defaults stay
off. The isolated package selects `control`, `s3`, `queues`, `topics`, `registry`,
`sse`, `cockpit`, `remote-read`, `ingestion` and `generative`. These include the
optional XML, AWS Query, multipart and SigV4 codecs. No new external dependency
is selected directly by these targets.

## Replay

Run from the repository root with the isolated lockfile and cached dependencies.
Use the [repository pins and full gates](FUZZING.md); the following subset
matches the per-target smoke bounds and adds a fixed libFuzzer seed. This
example is for a supported AddressSanitizer host (tested on x86_64 Linux).
Only the temporary copies are writable by libFuzzer.

```sh
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4
scripts/check_fuzz_harness.sh --metadata
python3 scripts/test-fuzz-inventory.py
cargo test --manifest-path fuzz/Cargo.toml --locked --offline --test scaleway_seeds
```

```sh
set -eu
export CARGO_PROFILE_RELEASE_DEBUG=0
corpus="$(mktemp -d)"
trap 'rm -rf "$corpus"' EXIT
targets="$(python3 scripts/check_fuzz_inventory.py)"
for target in $targets; do
    case "$target" in scaleway_*) ;; *) continue ;; esac
    cp -R "fuzz/seeds/$target" "$corpus/$target"
    cargo +nightly-2026-12-25 fuzz run --sanitizer address --codegen-units 16 \
        "$target" "$corpus/$target" -- \
        -runs=64 -max_len=16384 -timeout=10 -seed=78
done
```

The stable metadata gate includes rustfmt, locked metadata and dependency
checks, all-target Clippy with warnings denied, and locked integration tests.
The subset command is not a replacement for the full repository smoke gate.
The 64 executions include initialization and corpus replay. The deterministic
acceptance checks below, not libFuzzer's mutation order or coverage counters,
are the durable evidence. Codegen units affect build resources, not the input
policy.

## Corpus contracts

[Shared harnesses](../fuzz/support/scaleway/) use the same exercise functions
for fuzzing and [named-seed tests](../fuzz/tests/scaleway_seeds.rs). Each target
ignores inputs over 16,384 bytes, including any selector byte. For text seeds
it tries both the exact bytes and a copy with one final LF omitted. SSE
expectations use the complete bytes because the last line must be terminated.
An optional `hex:` prefix represents bytes for Remote Read or the ingestion
payload after its selector. Invalid hex does not fall back to raw bytes.
No declared length, sample count or chunk size controls an unbounded allocation.

The 40 Scaleway tests include 16 family replays with 175 named seeds (116
positive and 59 negative) and 24 focused checks. Each replay also asserts
the primary outcome for empty input and a single 0xff byte: 32 probes in
addition to the files. Only the forms target accepts those two inputs: an
empty Query value is valid, and multipart permits empty or binary file bytes.

A positive means the specified branch completed, not that an operation is
authorized. For example, a valid provider error is a positive error-codec case,
not an HTTP success. A negative can still exercise a secondary branch, such
as treating invalid XML as text to escape.

| Target | Input, checks and fixtures |
| --- | --- |
| `scaleway_json` | Compare types, decoded keys, strings, array order, cardinality and exact integer values with serde_json. Independently compare every number spelling with the original input, skipping quoted text and escapes. Check redacted debug, duplicate decoded keys, trailing input and one-byte-short budgets. |
| `scaleway_scalar` | ProtoJSON signed/unsigned integer narrowing, decimal exponents, timestamps with offsets, durations and `currency,units,nanos` money. Check canonical reparse and signed fractions without a floating-point integer oracle. |
| `scaleway_xml` | S3-namespaced list schema, repeated records, entities and CDATA. Check singleton requirements, decoded lengths, exact and insufficient slots, text writer/reader agreement and cleanup. |
| `scaleway_forms` | `name=value` or raw message body and the same bytes as a multipart upload. Independently construct AWS Query and multipart bytes; reject reserved/repeated fields, unsafe filenames, boundary collisions and insufficient output. |
| `scaleway_sse` | Strict UTF-8 SSE framing. Compare whole, irregular and small bytewise chunks, progress, event contents, ID persistence, retry, closed state and cleared scratch. Unfinished fields are not dispatched as final events. |
| `scaleway_routes` | Project/resource IDs, names, buckets, SRNs, messaging ARNs, locality/version, control targets and returned URL comparison. Check byte-exact construction, account filters, other-zone rejection and atomic capacity failure. |
| `scaleway_pages` | Exact numbered progression and rejection, opaque cursor transfer, repeated-token detection, cancellation and scratch erasure. Also checks Retry-After seconds and HTTP date, reset grammar, request/token triplets, longest wait, terminal schedule errors and non-mutation. |
| `scaleway_storage` | S3 object and version escaping in both addressing styles, conditional PUT headers, `length,part_size` plans and inclusive ranges. `checksum:` selects only the canonical padded digest, never an object key. `tags:` exercises tag XML; `policy:permission prefix` exercises the restricted bucket-policy encoder and resource binding. |
| `scaleway_signing` | Exact body, host, date, service headers, endpoint and expiry checks on signed S3 and messaging requests. Compare aws-chunked lengths and bytes across read widths, including trailers and partial drop. A GET target exercises presigning. Two C9 fixtures pin the full presigned target and SNS header. |
| `scaleway_registry` | Pin the exact set of accepted OCI and Docker image/index formats, descriptor roles, content identity and trailing rejection. Also repository names, standalone tags, pinned digests and Basic/Bearer challenges in read and write modes. No token exchange or reference following. |
| `scaleway_messages` | SQS and SNS typed Query bodies, list/error XML, exact project-prefixed QueueUrls, ARNs, nested redrive JSON, FIFO receipt/attribute handling and scoped subscription identities and endpoints. Provider digest reports are not authentication evidence. |
| `scaleway_cockpit` | C65 buffered HTTP response shapes including telemetry, federation text and inert configuration exports. Verify action/result correlation, media and throttled status rejection. Also GET vs form query bytes and C65b WSS tenant, authority and target preparation. |
| `scaleway_remote_read` | C65a `metric:` preflight or a raw Snappy block for a single `up` SAMPLES query over 1..=2 ms. Check complete decode, label sorting and selector correlation, sample bounds/order, query count, redaction and storage cleanup. No streamed XOR profile. |
| `scaleway_ingestion` | C66 uncompressed JSON, protobuf and binary Thrift. Check admitted item counts, identity/gzip agreement where supported, bounded wire size, typed Loki and Remote Write construction, and source erasure on both paths. Compression is SDK-owned. |
| `scaleway_generative` | C72-C74 preflight only. Check explicit project prefix, method, media, escaped inputs, nested schema shape, streaming flags, multipart file bytes, exact batch input object, short budgets and clean buffers. |
| `scaleway_control` | Generated Account v3 bindings. Default: ListProjects response with trusted project filter; `e`: HTTP 429 error envelope and details; `n`: CreateProject body review and read-only decision rejection. Compare blocking, Send async and local async observations. Check redaction and drop an unpolled reserved attempt, then require cleared buffers and no reuse. |

### Independent expectations

* JSON: integers never pass through a float comparison. The source span check
  covers signed zero, fraction and exponent spelling and values beyond u64.
  It still runs if serde_json reports a number out of range at the finite
  rounding boundary. It is not a second JSON grammar.
* Pages: a single digit from 0 through 8 selects that total and must complete a traversal
  of two-item pages. Other inputs retain the cursor verdict and separately
  exercise numbered counts. The fixed matrix checks 45 first-page and 30
  second-page count/total pairs plus six second-page total changes, with
  exact errors, unchanged progress on failure and no request after completion.
* Registry: a declared root media type must select exactly the matching
  shape and format. Omitting it allows both formats of the correct shape.
  A nested descriptor media type cannot select the document type.

### Selector bytes

* Cockpit: `q` query, `w` tail target, `m/M` instant/range, `x` exemplars, `s`
  series, `n` names, `d` metadata, `b` build, `f` federation, `l` logs,
  `t/e/T/h/v` trace, echo, search, scopes and tag values. `r/A/y/R` select
  active rules, alerts, rule export and a queued rule acknowledgment.
  `a/c/u/g/N/i/I/S` select receivers, configuration, status, groups,
  notifications, silences, one silence and a silence ID.
* Ingestion: `m/l/t` OTLP metrics/logs/traces, `z` Zipkin and `k` Loki JSON;
  uppercase equivalents for protobuf. `P` Remote Write, `J` Jaeger binary
  Thrift, `s` typed metric name and log line. The latter runs both checks and
  requires both to succeed. The larger Loki line limit is tested separately.
* Generative: `q/c/s` chat, streaming chat and schema; `r/i/f` streaming
  Responses text, image and opaque file data; `e/k` embedding and rerank;
  `a` streaming audio upload and `b` batch URL. References are never resolved.

## Generated bounds

[Codec limits](../fuzz/tests/scaleway/limits.rs) and
[data-plane limits](../fuzz/tests/scaleway/data_plane.rs) call the public
codecs directly or use a bounded exercise function outside the 16 KiB wrapper.
They synthesize fixed-size cases in memory, not giant seed files:

* JSON depth 32, 512 fields, 8,192-array entries, 1,024-byte keys, 128-byte
  numbers, six exponent digits, 1 MiB strings and 8 MiB input, plus one.
* XML leaf 2,048 bytes, Query 4,096 fields, multipart part 16 KiB, SSE
  1,024-byte lines, 4,096-byte frames, 64 events and 16 KiB streams.
* 64-byte cursor scratch, 1,024-byte names and keys, SDK multipart geometry
  without allocating object contents, signed chunks around 8 KiB, registry
  4 MiB and 1,024 descriptors, and an over-limit 8 MiB messaging reply.
* Every incomplete prefix of a reference Remote Read reply, 16 versus 17
  queries, binary ingestion truncations, a 4 MiB plus one batch, 25,000
  samples and 256 KiB log lines. Also 16 KiB buffered HTTP results, 1 MiB
  schemas, 4,096-byte audio and escaping expansion.

## Limits of this evidence

These are offline codec checks, not a live-service claim or exhaustive coverage.
The public control path is representative, not a replacement for the generated
operation matrix. YAML exports are inert, not general YAML parsing. The Log
Tail frame decoder, Generative result and typed SSE state machines, ingestion
acknowledgments, S3 operation-specific response decoders and registry transfer
state require authenticated session or private hooks. Exercise them in their
provider-owned mock suites, not by exposing raw wire escapes or supplying
credentials to these targets.

Keep separate execution evidence for allocation-failure injection, concurrent
credential changes, backpressure, stalled transports and cancellation at every
transfer boundary. This package checks selected cancellation, erasure and
no-progress invariants only. It tests existing signing interfaces, not the
cryptographic primitives. New regressions should be minimal synthetic cases
with an explicit outcome, never production content or libFuzzer's writable
corpus. Keep generated corpora and artifacts untracked.
