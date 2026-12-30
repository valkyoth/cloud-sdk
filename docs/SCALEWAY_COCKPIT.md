# Scaleway Cockpit: buffered HTTP operations

Enable `cockpit` for the [typed data plane](../crates/cloud-sdk-scaleway/src/cockpit/mod.rs).
It requires `alloc` plus the existing SHA-256 dependency for C13 plan
fingerprints. No default feature, native runtime or additional crate is
required. It does not create tokens, enable a service, provision sources,
look up URLs, ingest telemetry, speak gRPC, or follow returned links.

## Admission

The [C2 inventory](SCALEWAY_PROTOCOL_INVENTORY.md) groups HTTP methods more
broadly than the actual upstream routes. Of 84 Cockpit method/path rows,
8 are write entries (seven [HTTP ingestion](SCALEWAY_INGESTION.md)
routes and one native gRPC exclusion). Of the 76 C65 rows, 55 map to 68 concrete buffered
operations after wildcard expansion. Two more have dedicated implementations;
19 are not executable methods on the upstream resource:

- [Remote Read](SCALEWAY_REMOTE_READ.md) needs Prometheus protobuf and
  Snappy. Use `remote-read`, not form, JSON or raw byte substitutes.
- [Loki GET tail](SCALEWAY_LOG_TAIL.md) uses a caller-supplied, trusted
  WebSocket connector. It is not a finite HTTP result or a POST.
- An absent upstream method or missing required path segment cannot be
  inferred from an MDX group heading. No wildcard accepts a caller's path.
  Rule groups are set under a namespace, not the collection root.
- A supported route has a deliberately bounded parameter profile. Unsupported
  upstream options, Grafana APIs and unreviewed codecs remain unavailable.
  The [coverage ledger](SCALEWAY_COVERAGE.md) records each of the 19
  unmatched method/path pairs as `no-upstream-route`.

Pinned sources: [Scaleway endpoint groups](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/reference-content/cockpit-supported-endpoints.mdx),
[service limits](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/reference-content/cockpit-limitations.mdx),
[Prometheus](https://raw.githubusercontent.com/prometheus/prometheus/v3.5.0/docs/querying/api.md),
[Mimir](https://raw.githubusercontent.com/grafana/mimir/mimir-2.16.0/docs/sources/mimir/references/http-api/index.md),
[Loki](https://raw.githubusercontent.com/grafana/loki/v3.5.0/docs/sources/reference/loki-http-api.md),
[Tempo](https://raw.githubusercontent.com/grafana/tempo/v2.8.0/docs/sources/tempo/api_docs/_index.md) and
[Alertmanager v2](https://raw.githubusercontent.com/prometheus/alertmanager/v0.28.1/api/v2/openapi.yaml).
Supplementary evidence from the matching upstream tags:
[Mimir router](https://github.com/grafana/mimir/blob/mimir-2.16.0/pkg/api/api.go),
[Loki router](https://github.com/grafana/loki/blob/v3.5.0/pkg/loki/modules.go),
[Mimir ruler](https://github.com/grafana/mimir/blob/mimir-2.16.0/pkg/ruler/api.go),
[Loki ruler](https://github.com/grafana/loki/blob/v3.5.0/pkg/ruler/base/api.go),
[Alertmanager configuration handler](https://github.com/grafana/mimir/blob/mimir-2.16.0/pkg/alertmanager/api.go)
and [federation example](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/how-to/federate-scaleway-metrics.mdx).
These supplementary files are not additional C2 lock entries.

## Caller contract

1. Select the trusted project, region, endpoint kind and UUID independently
   from the issued credential and the operation. Use `Source::new` and
   `Source::destination` with C6 [endpoint validation](SCALEWAY_ENDPOINTS.md).
   The only origins are `https://<uuid>.<kind>.cockpit.<region>.scw.cloud`
   for `fr-par`, `nl-ams` and `pl-waw`. Use the manager ID for
   `alertmanager`, never the project or a metrics source. Validate control
   plane returns against this selection; never route via a response URL.
2. Bind a C7 [ProductToken](SCALEWAY_CREDENTIALS.md) to its independent
   issuance scope. Supply observed grants from the [regional v1 token
   schema](https://www.scaleway.com/en/developers/api/cockpit/regional/v1/schema.yml):
   `ReadMetrics`, `ReadLogs`, `ReadTraces` correspond to `read_only_*`;
   `MetricsRules`, `LogsRules`, `AlertManager` to `full_access_metrics_rules`,
   `full_access_logs_rules`, `full_access_alert_manager`. No implicit grants
   from write-only ingestion access. The caller attests grants; the server
   remains authoritative. `Session::new` captures the generation. The [C10
   adapter](SCALEWAY_TRANSFERS.md) issues only the
   [documented Bearer alternative](https://www.scaleway.com/en/docs/cockpit/troubleshooting/pusher-does-not-support-custom-http-headers/);
   no Basic, X-Token, IAM key or anonymous fallback. The full header value
   must fit the transport cap of 1024 bytes.
3. Choose `Request::{Metrics, Logs, Traces, Rules, Manager}`. Use `Via::Form`
   on supported routes to keep expressions out of URL logs. `prepare(source,
   bounds, storage)` validates, encodes and binds exactly one target and
   body. Never log the target or body. `Prepared::decode` consumes a fixture
   offline and does not attest delivery. Dropping the guard clears storage.
4. Independently acknowledge the exact `Budget::action`, a positive price
   estimate, spending ceiling, UTC validity, maximum delay (0-300 s) and
   runtime (1-300 s; Loki at most 60 s). The [C13
   workflow](SCALEWAY_WORKFLOWS.md) requires `Approval::BillableRead` for
   GET including federation, `BillableDestructive` plus
   `RemoteState::Satisfied` for deletion, rule/configuration replacement and
   silence changes, or `BillableMutation` for other POSTs including queries.
   `Action::risk` reports the required class. A caller observation is not a
   remote compare-and-set. Verify the selected configuration and quota first.
5. Call `submit_blocking`, `submit_async` (Send) or `submit_local_async` with
   a trusted authorized raw executor, prepared request, increasing nonzero
   nonce, budget, paired UTC/monotonic cancellation probe, and `Scratch`
   (response cap plus 140 header bytes). The executor must enforce the
   exact origin, one send, independent hard timeout and no redirects. With
   `blocking-rustls` or `async-rustls`, consume the session using
   `blocking_rustls(total, connect)` or `async_rustls(total, connect)`;
   then omit the executor argument. Total must equal the approved timeout.
   Async I/O needs the adapter runtime. Client creation performs no requests.

The single-use digest binds the reviewed bytes, endpoint and project, scope,
operation, C7 generation, nonce and limits. `last_submission()` separates
HTTP delivery from model success. A dropped unpolled future spends the nonce
but remains NotSent. After handoff a lost response, deadline, malformed data
or dropped future blocks the session until `reconcile(action, nonce,
resolution)` records external verification. Even readings may incur charges.
Reconciliation does not rearm the permit. No automatic replay. Persist
unresolved state and the high-water mark across replacement. HTTP 401/403 or
an unclassified uncertain handoff closes the credential generation; rebind
after rotation. HTTP 429 never authorizes an automatic retry. Blocking work
cannot be interrupted while in the executor. Wake or drop pending async work
for prompt cancellation. Protect caller inputs and transport-owned copies.

## Models and limits

- Targets are at most 8192 bytes and the combined request at most 256 KiB.
  Responses are capped at 8 MiB, errors at 64 KiB. Smaller caller caps are
  mandatory when storage is smaller. [C11](SCALEWAY_WIRE.md) checks UTF-8,
  duplicate JSON keys, nesting and token counts. The response is a typed
  projection, not a generic JSON object. Unknown nonessential metadata
  is discarded. Protect explicit copies made by `Text::with_text`.
- `Bounds` admits 1-5000 listing entries, 1-8192 aggregate samples or spans,
  and a maximum interval up to 30 days plus one hour. All request clocks
  are Unix seconds up to `u32::MAX`, with checked nanosecond conversion for
  Loki. Range steps are positive whole seconds. A query contains at most
  4096 bytes; repeated selectors are distinct and capped at sixteen.
  A duration bound on the HTTP interval is not a bound on the cost of
  arbitrary PromQL, LogQL or TraceQL. The caller must review expressions.
- Observe `Response::notices` before using samples. Native histograms retain
  bucket boundaries and textual values. Metric samples preserve lexical
  precision. Loki streams enforce the requested direction, entry limit,
  interval and 256 KiB line limit. Labels are limited to 15 per Loki stream
  and 65 per metric. Federation supports text exposition with ordinary
  ASCII names and escaped strings; not binary remote read.
- Tempo lookup requires a nonzero, lowercase, 32-digit hex trace ID.
  Each span must match the request, in hex or strict protobuf JSON Base64.
  A time-bounded response can describe only part of a trace. Tag queries
  expose distinct v1 and v2 models. Server links and generator URLs are
  never followed or forwarded.
- `Ruler::{Metrics, Logs, LegacyLogs}` selects an explicit backend.
  Namespace, group and tag path segments are unreserved ASCII names, never
  paths. A rule replacement is a single JSON flow mapping in YAML, with
  1-20 entries and a 15-86400 second evaluation interval. Rule lookbacks
  accept only simple s/m/h ranges up to one hour, without offsets, subqueries
  or timestamp modifiers. The server enforces tenant-wide quotas, including
  the 70-group metrics limit. HTTP 202 requires JSON with `"status":"success"`.
  Each of `error` and `errorType` must be absent, null or an empty string.
  Acceptance does not mean that evaluation is active.
- `Manager` supports the fixed v2 operations below. Silences require at least
  one positive exact matcher and a finite interval. Alert submissions carry
  1-100 typed alerts. A configuration replacement is deliberately limited to
  one independently trusted HTTPS receiver with a public DNS-style name and
  one unreserved path segment. It replaces the existing configuration, not
  a merge. Syntax cannot prove ownership, public DNS resolution or future
  reachability. No template, receiver URL or YAML escape hatch is accepted.
- Rule and Alertmanager GETs return separate protected YAML export variants,
  checked for media, UTF-8, size and envelope only. No runtime YAML parser
  is admitted. Treat `Configuration::with_export` as untrusted archival
  text, not a semantic configuration validator. Do not execute templates or
  trust links. No operation accepts this type as submission authority.

## Route mapping

The C2 pattern is shown for auditing only. See the [concrete templates and
contracts](../crates/cloud-sdk-scaleway/src/cockpit/catalog.rs).
`Form` is the POST equivalent of a typed GET query. The only administrative
writes on wildcard routes use the exact named segments from the templates.

| Source | Method | C2 pattern | Action or exclusion |
|---|---|---|---|
| metrics | GET | `/prometheus/api/v1/query` | `MetricInstant` |
| metrics | POST | `/prometheus/api/v1/query` | `MetricInstantForm` |
| metrics | GET | `/prometheus/api/v1/query_range` | `MetricRange` |
| metrics | POST | `/prometheus/api/v1/query_range` | `MetricRangeForm` |
| metrics | GET | `/prometheus/api/v1/query_exemplars` | `MetricExemplars` |
| metrics | POST | `/prometheus/api/v1/query_exemplars` | `MetricExemplarsForm` |
| metrics | GET | `/prometheus/api/v1/series` | `MetricSeries` |
| metrics | POST | `/prometheus/api/v1/series` | `MetricSeriesForm` |
| metrics | GET | `/prometheus/api/v1/labels` | `MetricLabels` |
| metrics | POST | `/prometheus/api/v1/labels` | `MetricLabelsForm` |
| metrics | GET | `/prometheus/api/v1/label/*` | `MetricValues` |
| metrics | POST | `/prometheus/api/v1/label/*` | No matching upstream method/path |
| metrics | GET | `/prometheus/api/v1/metadata` | `MetricMetadata` |
| metrics | POST | `/prometheus/api/v1/metadata` | No matching upstream method/path |
| metrics | GET | `/prometheus/api/v1/read` | No matching upstream method/path |
| metrics | POST | `/prometheus/api/v1/read` | [Binary Remote Read](SCALEWAY_REMOTE_READ.md) |
| metrics | GET | `/prometheus/api/v1/status/buildinfo` | `MetricBuild` |
| metrics | POST | `/prometheus/api/v1/status/buildinfo` | No matching upstream method/path |
| metrics | GET | `/federate` | `Federate` |
| metrics | GET | `/prometheus/api/v1/rules` | `MetricRules` |
| metrics | POST | `/prometheus/api/v1/rules` | No matching upstream method/path |
| metrics | DELETE | `/prometheus/api/v1/rules` | No matching upstream method/path |
| metrics | GET | `/prometheus/api/v1/alerts` | `MetricAlerts` |
| metrics | POST | `/prometheus/api/v1/alerts` | No matching upstream method/path |
| metrics | DELETE | `/prometheus/api/v1/alerts` | No matching upstream method/path |
| metrics | GET | `/prometheus/config/v1/rules` | `MetricGroups` |
| metrics | POST | `/prometheus/config/v1/rules` | No matching upstream method/path |
| metrics | DELETE | `/prometheus/config/v1/rules` | No matching upstream method/path |
| metrics | GET | `/prometheus/config/v1/rules/*` | `MetricNamespace`, `MetricGroup` |
| metrics | POST | `/prometheus/config/v1/rules/*` | `MetricSetGroup` |
| metrics | DELETE | `/prometheus/config/v1/rules/*` | `MetricDeleteGroup`, `MetricDeleteNamespace` |
| logs | GET | `/loki/api/v1/query` | `LogInstant` |
| logs | POST | `/loki/api/v1/query` | `LogInstantForm` |
| logs | GET | `/loki/api/v1/query_range` | `LogRange` |
| logs | POST | `/loki/api/v1/query_range` | `LogRangeForm` |
| logs | GET | `/loki/api/v1/labels` | `LogLabels` |
| logs | POST | `/loki/api/v1/labels` | `LogLabelsForm` |
| logs | GET | `/loki/api/v1/label` | `LogLabel` |
| logs | POST | `/loki/api/v1/label` | `LogLabelForm` |
| logs | GET | `/loki/api/v1/label/*` | `LogValues` |
| logs | POST | `/loki/api/v1/label/*` | `LogValuesForm` |
| logs | GET | `/loki/api/v1/tail` | [WebSocket tail](SCALEWAY_LOG_TAIL.md) |
| logs | POST | `/loki/api/v1/tail` | No matching upstream method/path |
| logs | GET | `/loki/api/v1/series` | `LogSeries` |
| logs | POST | `/loki/api/v1/series` | `LogSeriesForm` |
| logs | GET | `/loki/api/v1/rules` | `LogGroups` |
| logs | POST | `/loki/api/v1/rules` | No matching upstream method/path |
| logs | DELETE | `/loki/api/v1/rules` | No matching upstream method/path |
| logs | GET | `/loki/api/v1/rules/*` | `LogNamespace`, `LogGroup` |
| logs | POST | `/loki/api/v1/rules/*` | `LogSetGroup` |
| logs | DELETE | `/loki/api/v1/rules/*` | `LogDeleteGroup`, `LogDeleteNamespace` |
| logs | GET | `/api/prom/rules` | `LegacyGroups` |
| logs | POST | `/api/prom/rules` | No matching upstream method/path |
| logs | DELETE | `/api/prom/rules` | No matching upstream method/path |
| logs | GET | `/api/prom/rules/*` | `LegacyNamespace`, `LegacyGroup` |
| logs | POST | `/api/prom/rules/*` | `LegacySetGroup` |
| logs | DELETE | `/api/prom/rules/*` | `LegacyDeleteGroup`, `LegacyDeleteNamespace` |
| logs | GET | `/prometheus/api/v1/rules` | `LogRules` |
| logs | POST | `/prometheus/api/v1/rules` | No matching upstream method/path |
| logs | DELETE | `/prometheus/api/v1/rules` | No matching upstream method/path |
| logs | GET | `/prometheus/api/v1/alerts` | `LogAlerts` |
| logs | POST | `/prometheus/api/v1/alerts` | No matching upstream method/path |
| logs | DELETE | `/prometheus/api/v1/alerts` | No matching upstream method/path |
| traces | GET | `/api/echo` | `TraceEcho` |
| traces | GET | `/api/traces/*` | `TraceById` |
| traces | GET | `/api/search` | `TraceSearch` |
| traces | GET | `/api/search/tags` | `TraceTags` |
| traces | GET | `/api/v2/search/tags` | `TraceTagsV2` |
| traces | GET | `/api/search/tag/*/values` | `TraceValues` |
| traces | GET | `/api/v2/search/tag/*/values` | `TraceValuesV2` |
| alertmanager | GET | `/alertmanager/*` | `ManagerBuild`, `ManagerStatus`, `ManagerReceivers`, `ManagerSilences`, `ManagerSilence`, `ManagerAlerts`, `ManagerGroups` |
| alertmanager | POST | `/alertmanager/*` | `ManagerSetSilence`, `ManagerSend` |
| alertmanager | DELETE | `/alertmanager/*` | `ManagerExpireSilence` |
| alertmanager | GET | `/api/v1/alerts` | `ManagerConfig` |
| alertmanager | POST | `/api/v1/alerts` | `ManagerSetConfig` |
| alertmanager | DELETE | `/api/v1/alerts` | `ManagerDeleteConfig` |

## Offline verification

Run `cargo test --locked --offline -p cloud-sdk-scaleway --features cockpit --test cockpit`.
The [matrix](../crates/cloud-sdk-scaleway/tests/cockpit/matrix.rs) compares
the 55 buffered rows against the observed targets and exercises all 68 actions
via blocking, Send and local executors. See also the
[query](../crates/cloud-sdk-scaleway/tests/cockpit/queries.rs),
[administrative](../crates/cloud-sdk-scaleway/tests/cockpit/admin.rs) and
[lifecycle](../crates/cloud-sdk-scaleway/tests/cockpit/delivery.rs) fixtures.
These synthetic checks are not a live-service compatibility claim.
Run `python3 scripts/check_scaleway_protocol_execution.py` to bind the
matrix to the pinned source ledger, and `python3 scripts/test-scaleway-coverage.py`
to check that the excluded routes cannot silently change owner or method.
