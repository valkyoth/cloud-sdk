# Cockpit Remote Read (C65a)

Feature `remote-read` adds `cloud_sdk_scaleway::cockpit::remote_read`.
It enables `cockpit` and the C66 pins `pacn = "=0.1.0"` and
`prost = "=0.14.6"`, both without default features. The protocol is
`no_std` plus `alloc`; no generated protobuf, runtime, native compressor
or network client is required for offline use.

Use `cargo add cloud-sdk-scaleway --features remote-read`. The provider
reuses the control-independent metrics destination and the typed success
policy; credentials and authorization stay scoped to the data source.

This is the separate binary admission of **one** row deferred in
[C65](SCALEWAY_COCKPIT.md): metrics `POST /prometheus/api/v1/read`.
It does not add a C65 `Action` or permit GET, generic POST, remote write,
query strings, streaming or arbitrary headers. The
[Scaleway endpoint table](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/reference-content/cockpit-supported-endpoints.mdx)
identifies the path; the
[Mimir HTTP API](https://github.com/grafana/mimir/blob/mimir-2.16.0/docs/sources/mimir/references/http-api/index.md#remote-read)
specifies POST for Remote Read. This is a conservative compatibility
profile of the [unstable Prometheus API](#evidence-pins),
not a claim that every deployed backend supports every upstream option.

## Wire contract

The field numbers and response negotiation come from the
[pinned Prometheus protobuf files](SCALEWAY_INGESTION.md#evidence-pins)
`remote.proto` and `types.proto`.
The fixed headers follow the
[Prometheus client](#evidence-pins)
with an additional explicit protobuf Accept header:

```http
POST /prometheus/api/v1/read HTTP/1.1
Accept: application/x-protobuf
Accept-Encoding: snappy
Content-Type: application/x-protobuf
Content-Encoding: snappy
X-Prometheus-Remote-Read-Version: 0.1.0
```

The transport owns HTTP framing and host. Only the scoped credential
adapter supplies Authorization. The body is a single raw Snappy block
of a protobuf `ReadRequest`, not the Snappy framed format and not a
length-delimited protobuf stream.

| Message | Admitted fields |
| --- | --- |
| ReadRequest | 1: repeated Query in caller order; 2: packed response types `[0]` (SAMPLES only, explicit bytes `12 01 00` in hex) |
| Query | 1, 2: inclusive start and end as int64 Unix milliseconds; 3: repeated LabelMatcher |
| LabelMatcher | 1: EQ 0 or NEQ 1; 2: name; 3: value |
| ReadResponse | 1: one QueryResult per submitted query, same order |
| QueryResult | 1: repeated TimeSeries; empty result means no matches |
| TimeSeries | 1: ordered labels; 2: nonempty scalar samples |
| Label | 1: name; 2: value |
| Sample | 1: little-endian fixed64 IEEE-754 double; 2: int64 Unix milliseconds |

The encoder uses field order, minimal varints and proto3 default omission.
It never requests hints, regexes, or `STREAMED_XOR_CHUNKS`. No negotiation
fallback. Require HTTP 200, exactly the protobuf media type without
parameters and a single `snappy` content coding (ASCII case insensitive).
Only content-type and content-encoding are retained. Reject unknown
protobuf fields, groups, wrong wire types, nonminimal or overflowing keys,
lengths and integers, duplicate singular fields, invalid UTF-8, trailing
data, exemplars, histograms and unsupported streams. An omitted sample
value is positive zero, an omitted timestamp is the epoch. All double
bit patterns are preserved, including infinities, NaNs and stale markers;
use `Sample::value().to_bits()` before arithmetic where that matters.

## Preparing and reading

Use the [C6](SCALEWAY_ENDPOINTS.md) selection from the control plane:
trusted project, region (`fr-par`, `nl-ams`, `pl-waw`), metrics source
UUID and `CockpitKind::Metrics`. The host is always
`<source>.metrics.cockpit.<region>.scw.cloud` over HTTPS. No host,
tenant, account, organization or other route selector is taken from labels
or from a response. Selectors do not establish authorization.

1. Build `remote_read::Query` values using `Matcher::equal` and
   `Matcher::not_equal`. Require exactly one literal `__name__` equality.
   Each query is a conjunction in strict ASCII name order with no duplicate
   names. No sorting or silently dropping unsupported input. Require
   `0 <= start_ms <= end_ms`. Reject duplicate queries.
2. Call `Prepared::new(source, &queries, bounds, &mut storage)`. The sealed
   request borrows these immutable queries and protected compressed storage.
   Use `query_count()` and `body_len()` for sizing, never log query values.
   Drop scrubs all the supplied storage, including on preparation failure.
   `decode_block(self, block)` checks an **offline** body; this does not
   authenticate it, assert HTTP success or attest delivery.
3. On success inspect `Response::results()`, `QueryResult::series()`,
   `Series::labels()`, `Label::with_pair`, `Series::samples()` and
   `Sample::{timestamp_ms,value}`. Query results preserve request order.
   Series are normalized to full label-set order and duplicates per query
   rejected. Sample times must strictly increase within the selected
   inclusive range. Label names must be strictly increasing and include
   the metric. Check every returned series against all its query matchers.
   [Empty and absent labels are equivalent](#evidence-pins):
   `equal("job", "")` selects absence, `not_equal("job", "")` requires
   presence. Only the absent representation is admitted in responses.

Label names use `[A-Za-z_][A-Za-z0-9_]*`; metric names additionally allow
`:` in both positions. Label values are UTF-8 without control characters.
These restrictions are local policy, not universal Prometheus limits.
The protocol has no per-result request ID: equal or overlapping observations
cannot establish provenance by themselves. A trusted origin is essential.

## Limits and failure isolation

Use `cockpit::Bounds`. All five settings must be positive. Crossing a cap
is `Error::Limit`, never truncation. No server-side sample-limit or timeout
hint is injected; provision query cost and backend limits separately.

| Limit | Default | Maximum and interpretation |
| --- | ---: | --- |
| request_bytes | 65,536 | 262,144, fixed path plus protobuf and separately fixed path plus compressed bytes |
| response_bytes | 1,048,576 | 8,388,608, compressed and inflated bodies independently |
| items | 1,000 | 5,000 series summed across the batch |
| points | 5,000 | 8,192 samples summed across the batch |
| span_seconds | 86,400 | 2,595,600; sum of all interval widths, in milliseconds |
| Queries | - | 1-16 per batch |
| Matchers and labels | - | 64 matchers per query, 64 labels per series, 16,384 labels in the response |
| Text | - | 128 bytes per label name, 1,024 bytes per value |

[Raw Snappy](SCALEWAY_INGESTION.md#evidence-pins)
has **no checksum**. `pacn::snappy::compress_block` uses a 4,096-entry
u32 match table (16 KiB plus call frames on the stack); budget embedded
stacks accordingly. Incompressible data can grow. For a protobuf of `n`
bytes the crate suggests `n + n/6 + 64` bytes of output space; the request
cap still applies even with extra storage.

Review of [pacn 0.1.0](https://docs.rs/crate/pacn/0.1.0/source/src/snappy.rs):
`decompress_block` requires caller storage. It checks declared size,
copy offsets, overlapping copies, literal lengths, truncation and trailing
data, but accepts padded length prefixes and may leave a partially written
destination on error. Never decode into a visible result or size storage
directly from that prefix. This module checks a minimal nonzero u32 length
with prost, the independent caps and a necessary expansion bound (at most
64 bytes per three-byte COPY_2) before fallible allocation. It uses only
the raw block API, requires an exact return length and drops private,
scrubbed inflation storage on every path. It does not impose a unique
compressor encoding on otherwise legal literal/copy sequences.

The fixed-depth decoder checks all length delimiters before slicing and
charges counts before reserving collections. Peak memory includes caller
scratch, one expanded block and the separate owned output (text copies
plus bounded label, series and sample vectors). A byte cap is not a total
heap quota. Allocation failure is `Error::Allocation`. Samples are counted
before reservation to avoid reallocating sensitive numeric vectors.
No callbacks observe partial data. Drop clears owned text and scalar
storage. Inputs, fixture bytes, transport or OS copies and caller-made
copies remain the caller's responsibility. Diagnostics do not contain
labels, samples, bearer values or error payloads.

`BlockLength` and `Snappy` distinguish preflight and block validation;
`Protobuf` is malformed wire syntax and `Unsupported` is an unreviewed
field. `Label`, `Sample` and `Correlation` reject violated series or batch
invariants. A malformed last result discards all earlier results.

## Authority and delivery

1. Bind [C7](SCALEWAY_CREDENTIALS.md) `Credentials<ProductToken>` to
   the independently selected destination's authentication scope.
   `remote_read::Session::new(source, grants, &owner, now, highest)`
   requires the C65 `Grant::ReadMetrics`, rejects duplicate grants and
   snapshots one generation. Grants are caller attestations, not evidence
   of remote acceptance. No inference from ingestion permission.
2. Review the exact query and supply `remote_read::Budget` with
   `Approval::BillableMutation(PlanCost)`, `PermitValidity`, maximum
   delay 0-300 seconds and timeout 1-300 seconds. This is the conservative
   [C13](SCALEWAY_WORKFLOWS.md) class for a potentially billable POST;
   the operation itself reads metrics. The single-use plan binds
   `cockpit_metric_remote_read`, source, credential generation, nonce,
   target, headers, sensitive compressed request, limits and review.
3. Call `submit_blocking`, `submit_async` (Send), or `submit_local_async`
   with a **trusted** authorized raw executor, prepared request,
   strictly increasing nonzero nonce, budget, a paired `Observation`
   probe and `cockpit::Scratch`. Supply at least the response cap in body
   storage and 140 bytes of header storage. Both are scrubbed.
   This executor is inside the trust boundary: it receives protected
   Authorization and must send only once to the checked HTTPS authority,
   enforce hard timeouts, retain the two admitted headers, reject
   duplicates, never follow redirects and never auto-decompress.
   Do not use an untrusted callback or forward caller credentials.
4. Prefer the fixed native clients when available: consume the session
   via `blocking_rustls(total, connect)` or `async_rustls(total, connect)`,
   then omit the executor argument. Seconds must satisfy
   `1 <= connect <= total <= 300`. Total must equal the submitted timeout.
   The async adapter needs its runtime. C65a uses the C7 dispatch guard
   and protected buffered adapter directly for this closed Snappy POST;
   the full Bearer value must fit the transport header limit (1,024 bytes).
   General transfer coding restrictions stay unchanged.

The UTC and monotonic deadline begins at the first observation. Budgeted
time must fit both permit and credential lifetimes. Check cancellation,
time regression and handoff delay before sending. Recheck on pending polls,
before decoding and again before releasing a successful model. A blocking
executor or synchronous decoder cannot be interrupted mid-call. Wake or
drop suspended futures for timely cancellation; no implicit timer or retry.

Inspect `last_submission()` and `high_water_mark()`. A fresh nonce is
spent even on local failure or dropping before the first poll. Delivery is
independent of typed success. A pre-handoff failure is `NotSent`. Lost
responses, dropped attempts, timeouts after handoff, service failures and
malformed 200s block further submissions until `reconcile(nonce, resolution)`
records independent evidence. Never replay automatically. Persist unresolved
state and the high-water mark across session replacement.

HTTP 401/403 (including an observed status on a transport failure) and
unknown delivery without a classified final response close that credential
generation. Rotate independently and bind a new session. HTTP 429 reports
`Throttled`, not retry permission; a redirect or other unexpected status
is `Status(code)`. A trusted transport can reject a response before the
provider sees it, yielding `Transport` with any observed status retained
in `Submission`. Neither a server message nor a redirect target is exposed.

## Offline evidence

The named fixture uses independent literal Snappy and protobuf bytes,
including the exact path, method, scoped bearer overlay, fixed header set,
one scalar sample and all three executor modes. No credentials or live I/O
are needed:

```sh
python3 scripts/check_scaleway_codec_pins.py
cargo test --locked --offline -p cloud-sdk-scaleway --features remote-read \
  --test remote_read remote_read_exact_post_and_decode_all_three_modes -- --exact
```

## Evidence pins

The [ingestion evidence](SCALEWAY_INGESTION.md#evidence-pins) also covers
Prometheus v3.5.0 `prompb/remote.proto`, `prompb/types.proto` and Snappy
1.2.2 `format_description.txt`. Those files are verified once, not repeated
here. The following three supplemental files cover the client's Remote Read
header choices, API stability and empty-label semantics. All hashes were
checked against raw upstream bytes on 2026-12-28. Use
`python3 scripts/check_scaleway_codec_pins.py --fetch` for a fresh public
comparison. This is separate from making any Cockpit request.

| Reference | SHA-256 |
| --- | --- |
| [Prometheus Remote Read client](https://raw.githubusercontent.com/prometheus/prometheus/v3.5.0/storage/remote/client.go) | `ecc0500c7bc3480895264a86ca9c8b0728978da1aaaf4018874af9d2128d8990` |
| [Prometheus Remote Read API](https://raw.githubusercontent.com/prometheus/prometheus/v3.5.0/docs/querying/remote_read_api.md) | `ca42719612cf07dd6e247f83daad53c0be76d1f82d3ba8fe2ce30a1494a48380` |
| [Prometheus data model](https://raw.githubusercontent.com/prometheus/docs/2397028e2a89442aa38efd02d61b3c7cdff32b96/docs/concepts/data_model.md) | `03d8b2c8441c12daadad073fbc5ed527d3e36030d39fa62dfa17368ff701d6d2` |
