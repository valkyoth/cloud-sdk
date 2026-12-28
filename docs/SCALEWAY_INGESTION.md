# Scaleway Cockpit HTTP ingestion

Enable `cloud-sdk-scaleway/ingestion` for `no_std + alloc`.
Add `blocking-rustls` or `async-rustls` for the native HTTPS clients.
The default build has no telemetry codecs, runtime or network access.

**Every submission can cost money**, including data you push about your
own Scaleway resources. Set application budgets before confirming. This API
does not create sources or tokens, look up credentials, retry, deduplicate,
follow redirects, query data, or infer permission from a URL.

## Choose a batch

Use a typed builder when sending Prometheus samples or Loki lines. The SDK
counts individual samples and records, not streams. Caller-owned strings and
samples are not cleared. Emit a complete sorted label set per series; never
send the same series concurrently. Preserve sample order across batches.

```rust
use cloud_sdk_scaleway::ingestion::{Batch, Entry, LogStream, Sample, Series};
# fn main() -> Result<(), Box<dyn core::error::Error>> {
let metrics = Batch::remote_write(&[Series {
    labels: &[("__name__", "queue_depth"), ("queue", "inbox")],
    samples: &[Sample { timestamp_ms: 1_700_000_000_000, value: 4.0 }],
}])?;
let logs = Batch::loki(&[LogStream {
    labels: &[("service", "worker")],
    entries: &[Entry {
        timestamp_ns: 1_700_000_000_000_000_000,
        line: "job complete",
        metadata: &[("stage", "archive")],
    }],
}])?;
assert_eq!((metrics.items(), logs.items()), (1, 1));
# Ok(())
# }
```

With an existing collector or exporter, hand off **one uncompressed
document**, without a length prefix or RPC envelope. The SDK checks the
bounded structure and applies the selected coding exactly once. It clears
the entire mutable input, even on failure. The following example is offline.

```rust
use cloud_sdk_scaleway::ingestion::{Batch, Compression, Encoding, Format, Signal};
# fn main() -> Result<(), Box<dyn core::error::Error>> {
let mut document = br#"{"resourceLogs":[{"scopeLogs":[{"logRecords":[
  {"timeUnixNano":"1700000000000000000","body":{"stringValue":"job complete"}}
]}]}]}"#.to_vec();
let format = Format::Otlp(Signal::Logs, Encoding::Json, Compression::Gzip);
let batch = Batch::from_uncompressed(format, &mut document)?;
assert_eq!(batch.items(), 1);
assert!(document.iter().all(|byte| *byte == 0));
# Ok(())
# }
```

## Bind and submit

Use a pre-existing, writable **custom** source and a regional Cockpit token
with Push permission for the chosen signal. Establish the source's provenance
and grant outside the SDK. `Source::custom` asserts that decision; it cannot
recognize a built-in source just from a UUID. Keep [credential assignment](SCALEWAY_CREDENTIALS.md)
separate from operation selection. Do not derive the assignment from an
incoming batch or a URL supplied by an exporter.

Review the exact source, signal, records, transmitted length and possible
partial acceptance. For each proposal supply a fresh
`cloud_sdk_scaleway::cost::CostApproval`. Its core `PlanCost` requires a
positive price no greater than the approved ceiling, in one currency and
scale. Use independently established prices; do not assume zero or synthesize
a charge. The byte and record checks below are separate application limits.
Neither approval nor a receipt establishes the final bill or aggregate spend.

```rust
use cloud_sdk::{
    authentication::{CredentialLifetime, CredentialTimestamp},
    operation::{PermitClock, PermitValidity, PlanCost},
    rate_limit::WallClockTimestamp,
    transport::StreamLimits,
};
use cloud_sdk_scaleway::{
    cost::CostApproval,
    credentials::{Credentials, ProductToken},
    identity::{ProjectId, Region, ResourceId},
    ingestion::{Batch, Client, Receipt, RequestTimeouts, Signal, Source},
};
use core::time::Duration;

fn submit_logs(
    project: ProjectId<'_>, assigned_id: ResourceId<'_>, target_id: ResourceId<'_>,
    token_input: &mut [u8], lifetime: CredentialLifetime, batch: Batch,
    clock: impl Fn() -> (CredentialTimestamp, WallClockTimestamp),
    cost: PlanCost, validity: PermitValidity, permit_clock: &(dyn PermitClock + Sync),
) -> Result<Receipt, Box<dyn core::error::Error>> {
    let token = ProductToken::from_mut_bytes(token_input)?;
    let mut configured_host = [0; 128];
    let assigned = Source::custom(project, Region::FrPar, Signal::Logs,
        assigned_id, &mut configured_host)?;
    let mut audience = [0; 512];
    let scope = assigned.credential_scope(&mut audience)?;
    let owner = Credentials::new(scope, token, Some(lifetime), clock().0)?;

    let mut host = [0; 128];
    let source = Source::custom(project, Region::FrPar, Signal::Logs, target_id, &mut host)?;
    let timeouts = RequestTimeouts::new(Duration::from_secs(30), Duration::from_secs(5))?;
    let transport = source.blocking_adapter(timeouts)?;
    let client = Client::new(source, &transport)?;
    let limits = StreamLimits::new(1_048_576, 8192, 256, 2048, 2)?;
    let proposal = client.prepare(batch, limits)?;
    if proposal.batch().items() > 200 || proposal.batch().uncompressed_len() > 524_288 {
        return Err("application ingestion budget exceeded".into());
    }
    let snapshot = owner.snapshot(scope, clock().0)?;
    let approval = CostApproval::new(cost, validity, permit_clock);
    let receipt = proposal.confirm_mutation_and_cost(approval)
        .execute_blocking(&snapshot, clock, &mut [0; 8192])?;
    Ok(receipt)
}
```

Retain the owner and the client for repeated **independently approved**
attempts. Use a fresh monotonic credential time and a Unix wall-clock
observation for HTTP dates. No implicit clock is consulted. For async
Rustls use `source.async_adapter(timeouts)?` with a running runtime.
The execution clock is sampled when the future runs. The separate trusted
`PermitClock` returns nondecreasing Unix seconds. Immediately before handing
off the upload, the SDK checks the billable operation, scope and
`issued_at <= now < expires_at`. An early or expired review fails with
`Error::Cost` and `NotSent`, releases the credential reservation and sends
no bytes. Dropping an unpolled future samples neither clock. The approval is
consumed even on cancellation or rejection; expiry does not interrupt an
already dispatched upload.

```rust
# use cloud_sdk::{authentication::CredentialTimestamp, rate_limit::WallClockTimestamp,
#     transport::AsyncTransferExecutor};
# use cloud_sdk_scaleway::{cost::CostApproval, credentials::{ProductToken, CredentialSnapshot},
#     ingestion::{Failure, Proposal, Receipt}};
# async fn send<T: AsyncTransferExecutor>(
#     proposal: Proposal<'_, T>, snapshot: &CredentialSnapshot<'_, ProductToken>,
#     approval: CostApproval<'_>,
#     clock: impl FnOnce() -> (CredentialTimestamp, WallClockTimestamp) + Send,
# ) -> Result<Receipt, Failure> {
let mut scratch = [0; 8192];
let call = proposal.confirm_mutation_and_cost(approval);
let receipt = call.execute_async(snapshot, clock, &mut scratch).await?;
# Ok(receipt)
# }
```

`execute_local_async` takes the same arguments on local-only executors.
Only supply a trusted [finite transfer executor](../crates/cloud-sdk-reqwest/TRANSFERS.md):
it sees the outgoing token and telemetry bytes. This product uses neutral
`PreparedTransfer` directly because the generic provider handoff admits
only identity request coding. The prepared operation binds the exact
project, region, signal, data-source ID, HTTPS host, port and base path.
It sends only the product token in `X-Token`; there is no control credential,
tenant override or authorization fallback. The adapter owns User-Agent
and Content-Length. No trailing headers or compressed responses are admitted.

## HTTP profiles

The [locked Cockpit inventory](../provider-drift/scaleway/protocols/inventory.json)
uses one host per data source:
`<data-source-id>.<signal>.cockpit.<region>.scw.cloud` over HTTPS.
Use `fr-par`, `nl-ams` or `pl-waw`. All rows below are literal POST paths.
No user-selected suffix, query, content type or coding is forwarded.

| Signal and path | Plain document and request encoding | Accepted status |
| --- | --- | --- |
| metrics `/api/v1/push` | `RemoteWrite`: v1 WriteRequest protobuf, Snappy block, Content-Encoding snappy and X-Prometheus-Remote-Write-Version 0.1.0 | 200, 202, 204 |
| logs `/loki/api/v1/push` | `LokiProtobuf`: PushRequest, intrinsic Snappy block and no additional coding; or `LokiJson`: streams with string nanoseconds, optional gzip | 204 |
| metrics `/otlp/v1/metrics` | `Otlp`: ExportMetricsServiceRequest, JSON or protobuf, optional gzip | 200 |
| logs `/otlp/v1/logs` | `Otlp`: ExportLogsServiceRequest, JSON or protobuf, optional gzip | 200 or Loki's empty 204 |
| traces `/otlp/v1/traces` | `Otlp`: ExportTraceServiceRequest, JSON or protobuf, optional gzip | 200 |
| traces `/jaeger` | `Jaeger`: binary Thrift Batch, not a submitBatches envelope | 202 |
| traces `/zipkin` | `Zipkin`: v2 JSON span array or protobuf ListOfSpans, optional gzip | 202 |

Media: `application/x-protobuf`, `application/json` or
`application/vnd.apache.thrift.binary`. The Jaeger and Zipkin receivers use
the **Scaleway paths**, not their standalone upstream routes. The Zipkin
receiver selects v1 only for a v1-specific path, which is not listed here.
Do not infer generic Tempo APIs, Remote Write v2, LZ4 extensions, OTLP
profiles, UDP, compact Thrift, query or control-plane endpoints.

The eighth ingestion entry in the source inventory,
`/opentelemetry.proto.collector.trace.v1.TraceService/Export`, names the
OTLP **gRPC** method, not another OTLP/HTTP JSON or protobuf endpoint.
It remains excluded by both the HTTP operation set and the destination
policy. The [inventory test](../crates/cloud-sdk-scaleway/src/ingestion/tests/http/binding.rs)
accounts for this row explicitly. No gRPC, HTTP/2 or trailer support is implied.

## Limits and lifetimes

- Local limits: 4 MiB each before and after coding, 25,000 items, 256 KiB
  per Loki line, 16 KiB response, 8 KiB retained response headers and a
  1,024-byte unprefixed product token. The C11 [JSON bounds](SCALEWAY_WIRE.md)
  can further restrict a document. The actual stream budget is caller supplied.
  Use an adequate scratch size and chunk/observation budget for the encoded size.
- Enforce per-source rates across attempts separately; a local batch ceiling
  is not the service's sustained or burst quota. The pinned limits describe
  25,000 Mimir samples/sec and a Loki 4 MB rate setting. The SDK permits
  65 Prometheus or 15 Loki stream labels, 1,024-byte names and 2,048-byte
  values. Typed label sets must be sorted, unique and nonempty. Use standard
  ASCII label names and include `__name__` for metrics.
- Plain protobuf and JSON admission checks the pinned structural profile:
  lengths, wire types, repeated fields, identifiers, item counts, timestamps
  and selected signal constraints. Unknown schema fields are rejected, not
  upgraded into capabilities. This is not a full collector or a prediction
  of backend validity. No metrics translation, aggregation, duplicate-series
  tracking, cardinality accounting, cross-batch sorting or stale-marker
  synthesis occurs. Preserve the exact stale NaN bits if needed.
- The complete finite batch is validated and encoded before dispatch; C10
  then streams it once, **not** from an unbounded live feed. Caller input,
  protected decoded JSON, encoded bytes, gzip scratch and transport buffers
  can coexist. Budget for these allocations. The pinned gzip encoder has
  two 32,768-entry i32 tables plus call frames on the stack. Cross-checks
  establish compilation only, not suitability for a small embedded stack.
- Private payload, working, credential and response buffers are cleared on
  drop. This does not erase the caller's original strings, application logs,
  compiler/codec temporaries, network/TLS copies or server storage.
  Never log telemetry, credentials, headers or returned server text.

## Interpret the result

Check `Receipt::acceptance`, not just the HTTP status. `Acknowledged` is a
backend acknowledgment without record-level details (including an empty
Mimir 200 without media). Remote Write response content is ignored after
bounded HTTP checks. OTLP requires a matching representation and distinguishes
`Complete`, `Warning` and `Partial { rejected }`. The count refers to **data
points**, log records or spans, not resource groups. The SDK discards server
text and rejects a count larger than the submitted count. A partial response
does not identify the rejected items. **Never retry a partial batch.**

A `Failure` retains `phase()`, `observed_status()` and `error()`. A 400 may
already have ingested valid records. Loki 260 means blocked, not success.
413 signals a size problem. 429 signals quota pressure. A parsed
`Retry-After` on a rejection is advisory, never replay permission. Use
`source.rate_scope()` with the [caller-controlled gate](SCALEWAY_PAGINATION.md)
to partition later work. Malformed success, early success without EOF,
timeouts and lost acknowledgments require reconciliation. Only
`DeliveryPhase::NotSent` excludes delivery. This is a one-attempt primitive,
not an autonomous Prometheus relay. Any caller-managed retry or backoff
strategy must account for possible duplicates, cost and fresh authorization.

401/403 retire the captured generation, as does cancellation while reserved
or uncertain transport failure without a final status. Other classified
final statuses release the reservation. Dropping an unpolled future does
not reserve credentials. A consumed proposal or submission cannot be cloned
or replayed, but the SDK cannot prevent a caller submitting the same data
again in a new batch.

## Offline verification

```sh
python3 scripts/check_scaleway_codec_pins.py
python3 scripts/test-scaleway-codec-pins.py
python3 scripts/check_scaleway_protocols.py
python3 scripts/check_scaleway_protocol_execution.py
cargo test --locked --offline -p cloud-sdk-scaleway --features ingestion
cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib ingestion::
cargo clippy --locked --offline -p cloud-sdk-scaleway --features ingestion --all-targets -- -D warnings
CARGO_NET_OFFLINE=true python3 scripts/check_scaleway_examples.py
```

The [wire fixtures](../crates/cloud-sdk-scaleway/src/ingestion/tests/http.rs)
exercise 21 representations in each of the three execution modes and
match the seven HTTP contracts in the ledger. All examples and fixtures
run without credentials or network access. Native adapter tests construct
clients but never contact the service.

The `ingestion` feature pins [prost 0.14.6](https://docs.rs/prost/0.14.6/prost/)
without std or derive for borrowed wire framing and numeric encoding. The
existing bytes package, exposed through prost, supplies checked big-endian
reads for the Jaeger IDL validator. [pacn 0.1.0](https://docs.rs/pacn/0.1.0/pacn/)
supplies allocation-free Snappy block and gzip encoders over caller-bounded
storage. In this feature, only fixtures decompress input. The separate
[Remote Read](SCALEWAY_REMOTE_READ.md) decoder uses bounded Snappy
decompression for responses. Cargo.lock pins archive
checksums. Neither dependency is part of the default feature graph.

## Evidence pins

The [protocol inventory](SCALEWAY_PROTOCOL_INVENTORY.md) owns the archived
Scaleway endpoints (lines 46-47, 98-99 and 134-137), limitations, Mimir
2.16.0, Loki 3.5.0, Tempo 2.8.0 and OTLP 1.7.0 contracts. These define the
provider/upstream intersection. The following supplemental sources were
reviewed on 2026-12-28. Links include the exact revision or release tag.
Hashes cover raw file bytes. The SDK never downloads these sources. The
30 rows include Snappy's raw block format, also used by Remote Read.
The [Remote Read supplement](SCALEWAY_REMOTE_READ.md#evidence-pins)
covers three additional Prometheus files without duplicating shared pins.

The [offline checker](../scripts/check_scaleway_codec_pins.py) compares both
tables, including their order, with the [independent source list](../scripts/scaleway_codec_sources.py).
It checks the local evidence, not the current contents of an upstream file.
To compare public bytes explicitly, run
`python3 scripts/check_scaleway_codec_pins.py --fetch`. Only fixed HTTPS
targets are requested. The checker rejects redirects and compressed bodies.
Limits are 64 KiB and 15 seconds per file, 1 MiB and 120 seconds overall.
It prints lengths and hashes on drift, never installs changes or archives
third-party content. Exit 0 means agreement, 1 means complete observation
with changed bytes, and 2 means invalid evidence or incomplete observation.

The combined `check_scaleway_drift.py` runs the same local gate and adds
public comparison under `--fetch` and `--release`. Review a new revision
and its exact bytes before updating both the source list and the affected
table. Upstream changes alone do not authorize a new target or format.

| Reference | SHA-256 |
| --- | --- |
| [Scaleway OTLP metrics and logs](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/how-to/send-metrics-logs-to-cockpit-with-otlp.mdx) | `1a93571f14bd74e43c3bbb769951eff8ad2bbcfd02a3d0631aafdf39a494f552` |
| [Scaleway traces HTTP path](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/how-to/activate-push-traces.mdx) | `5c7a3ae0680f899bae1f29f638a96c84ab48d1a0a87ded1b5c1c8bd6d430a384` |
| [Scaleway token permissions and cost](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/how-to/create-token.mdx) | `8dd245a0e8cd84da0821a333777c77fd6663a5063255e045583405cd9d9f99ae` |
| [Scaleway token headers](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/troubleshooting/pusher-does-not-support-custom-http-headers.mdx) | `9dacfb15b87b467d50eb55f2c07c3c2e1196d00efc099690f92bafe9a6f6f467` |
| [Scaleway usage and quotas](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/reference-content/understanding-cockpit-usage.mdx) | `c4c01f88895ddd8357f9454598ce6e159bc5e36231677e5e1a692c32e27055fd` |
| [Prometheus Remote Write v1](https://raw.githubusercontent.com/prometheus/docs/2397028e2a89442aa38efd02d61b3c7cdff32b96/docs/specs/prw/remote_write_spec.md) | `9e50960abf9f566bf94da50a4b2e8cb8a82cc7c978052fbd607d8a1fa7bbf389` |
| [Prometheus remote.proto](https://raw.githubusercontent.com/prometheus/prometheus/v3.5.0/prompb/remote.proto) | `489d69b2a18db3394dc471ca9d4acf984f202b90b7fc89cdd6df605fb29135cb` |
| [Prometheus types.proto](https://raw.githubusercontent.com/prometheus/prometheus/v3.5.0/prompb/types.proto) | `e89cd64c7b7131c3fc5305272c0716ba203636795a8e4e55bdec64c92106bbfe` |
| [Mimir v1 push handler](https://raw.githubusercontent.com/grafana/mimir/mimir-2.16.0/pkg/distributor/push.go) | `f8633dfdcffbdfba2f9d0068a73d3d81d52b42d1f8bc89db50a64982aa3b82f3` |
| [Mimir OTLP media and responses](https://raw.githubusercontent.com/grafana/mimir/mimir-2.16.0/pkg/distributor/otel.go) | `9a6c021f47bc55dd7410b69b64fa557f11ec227116614772a0c7336c27edf0c1` |
| [Loki push.proto](https://raw.githubusercontent.com/grafana/loki/v3.5.0/pkg/push/push.proto) | `47456eccd4f53369c8abf26d490058b48ed0b02c41a76e1fdc1b0ff8bc594aee` |
| [Loki OTLP media](https://raw.githubusercontent.com/grafana/loki/v3.5.0/pkg/loghttp/push/otlp.go) | `b4552cd0f2454382d821af58cae26b3ac482bb2fb718d37c225fe49a8dc4c4f1` |
| [Loki success statuses](https://raw.githubusercontent.com/grafana/loki/v3.5.0/pkg/distributor/http.go) | `16ce8f6f5b87878a45273bdd77e37f15557495f7fc08aaafb0baeb50d28c2c77` |
| [OTLP common.proto](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/common/v1/common.proto) | `f9eba928880a84964aedf178c34d0ac6245eb4a520d7cab383f932b4bcbca4ad` |
| [OTLP resource.proto](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/resource/v1/resource.proto) | `be315021ab29992f38555a42fd4e0b15a761b13359c5f8d54c918eec55586715` |
| [OTLP metrics.proto](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/metrics/v1/metrics.proto) | `f54b7bdc4effc6c8cc9b01dff316e3aca19341479bec42cb72adc53e23e3663a` |
| [OTLP metrics service](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/collector/metrics/v1/metrics_service.proto) | `2bb3c6adee5f7609c8a32c5e4b1ec57057320015e298e9cf136699a42abc24d7` |
| [OTLP logs.proto](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/logs/v1/logs.proto) | `91e42ca14a09f7de338a7870583319445fcf5b9d9e7090effa4a52958f603ca8` |
| [OTLP logs service](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/collector/logs/v1/logs_service.proto) | `0252687fc8f59d139ced709d383e83678e9bd4957bdbe76077242f1c32363fa5` |
| [OTLP trace.proto](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/trace/v1/trace.proto) | `94b0201460115874b71a0316ea7f9329f222a1afec9f811251f3a98c25bb5b45` |
| [OTLP TraceService.Export](https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto/collector/trace/v1/trace_service.proto) | `03c8cc4e3e101087d884392d6eda32152ad5cd696e6344f50deaa59804a75c7a` |
| [Jaeger Batch IDL](https://raw.githubusercontent.com/jaegertracing/jaeger-idl/v0.5.0/thrift/jaeger.thrift) | `745e62946cbe5f17e299d1306d182fdecfca9a27c73327408e378ef20b43367d` |
| [Apache binary Thrift](https://raw.githubusercontent.com/apache/thrift/v0.22.0/doc/specs/thrift-binary-protocol.md) | `4c0247e3661886be482e10f4e2e3ad7261757f72e4071a0fd347001491ed4194` |
| [Tempo receiver versions](https://raw.githubusercontent.com/grafana/tempo/v2.8.0/go.mod) | `ad7413d2d9290b7c4d96433977d1a0a21710b4396bcc5aa97609614defe6e8be` |
| [Collector OTLP HTTP responses](https://raw.githubusercontent.com/open-telemetry/opentelemetry-collector/v0.124.0/receiver/otlpreceiver/otlphttp.go) | `91faf9898669649acbca7c9b306f8b35b67ee7a76e34877379c9392a4b087b0f` |
| [Collector Jaeger HTTP](https://raw.githubusercontent.com/open-telemetry/opentelemetry-collector-contrib/v0.124.1/receiver/jaegerreceiver/trace_receiver.go) | `68df48c701f162203a0aff824241c33880cae30fd4ad4a21e1d0d739f5118f72` |
| [Zipkin v2 REST API](https://raw.githubusercontent.com/openzipkin/zipkin-api/069ec8d1c7b58578d338b39f60abb211b7212618/zipkin2-api.yaml) | `82071a1a291828fae6e58f693915ad3be6248485b9368056439dcc0165c30b91` |
| [Zipkin ListOfSpans schema](https://raw.githubusercontent.com/openzipkin/zipkin-api/069ec8d1c7b58578d338b39f60abb211b7212618/zipkin.proto) | `8b73a4c3b2080e7faee84876f056d3307c68f40ec07567d6c24ce1530613c188` |
| [Collector Zipkin HTTP](https://raw.githubusercontent.com/open-telemetry/opentelemetry-collector-contrib/v0.124.1/receiver/zipkinreceiver/trace_receiver.go) | `9865218d7d005affa6156989525366286b0e3f3065cd5bf3bfa24c82f2cea4b1` |
| [Snappy raw block format](https://raw.githubusercontent.com/google/snappy/1.2.2/format_description.txt) | `66e33c4190e7be39477864d58ad7b581ca0e65e9aca4e97e91db45256ee9a203` |
