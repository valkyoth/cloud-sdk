# Scaleway Cockpit: Loki log tail

Enable `cockpit` and use [`cockpit::tail`](../crates/cloud-sdk-scaleway/src/cockpit/tail.rs).
This is one finite, caller-authorized observation of a live log feed. It
requires a trusted application-supplied WSS implementation. Neither the
[buffered HTTP APIs](SCALEWAY_COCKPIT.md), raw HTTP executors nor any
native HTTP adapter handle this switch. No new runtime or dependency is
required by the provider.

## Source and policy

- [Scaleway's supported endpoints](https://www.scaleway.com/en/docs/cockpit/reference-content/cockpit-supported-endpoints/)
  identify the logs data source in `fr-par`, `nl-ams` or `pl-waw` and list the
  tail route in a group of query methods. The narrower [Loki streaming
  contract](https://grafana.com/docs/loki/latest/reference/loki-http-api/#stream-log-messages)
  defines a GET upgrade. This operation uses exactly
  `wss://<source-id>.logs.cockpit.<region>.scw.cloud/loki/api/v1/tail`
  on port 443. No POST, insecure WS, polling approximation or arbitrary URL.
- Use the same regional Cockpit product token binding as other protected
  queries and independently check `read_only_logs`. Of [Scaleway's token
  header options](https://www.scaleway.com/en/docs/cockpit/troubleshooting/pusher-does-not-support-custom-http-headers/)
  this profile uses only Bearer (1024 bytes including the scheme and space).
  No IAM key, URL credentials, anonymous
  fallback, tenant header, browser cookies or implicit auth retry.
- [Cockpit limits](https://www.scaleway.com/en/docs/cockpit/reference-content/cockpit-limitations/)
  inform the local maximum lookback (30 days plus one hour), 5000 entries,
  60 seconds total runtime and bounds on log data. The SDK applies these
  conservatively, including to a live stream. The WSS-only transport profile,
  local byte and frame budgets and exact 101 requirement are SDK policy.
- Tail is best effort. Even a clean close with zero reported drops is not a
  completeness guarantee. For historical coverage use separately authorized,
  bounded `Logs::Range` requests. Never resume from the last timestamp alone.

## Authorize and observe

Resolve the source independently. Issue a [C7 product token](SCALEWAY_CREDENTIALS.md)
for `source.destination(...).authentication(...).credential_scope()`. C7
uses the HTTPS authority of this exact data source. WSS has a distinct
typed endpoint, single-operation session and admission path; it cannot be
selected as an HTTP executor. Persist the nonce high-water mark and
outstanding uncertainty across restarts. Keep the session to inspect
`last_submission()` after any failure.

```rust
# use cloud_sdk::operation::{PermitValidity, PlanCost};
# use cloud_sdk_scaleway::{
#     cockpit::{Grant, Observation, Source, tail::*},
#     credentials::{Credentials, ProductToken},
#     identity::ProjectId,
#     workflow::Approval,
# };
# fn observe<'a>(
#     source: Source<'a>, project: ProjectId<'a>,
#     owner: &Credentials<'a, ProductToken>, connector: &impl BlockingConnector,
#     start_nanos: u64, previous_nonce: u64, cost: PlanCost, validity: PermitValidity,
#     clock: impl Fn() -> Observation, scratch: &mut [u8],
#     accept_whole_event: impl Fn(&Event) -> bool,
# ) -> Result<Report, Error> {
let logs = LogSource::new(source, project)?;
let mut session = Session::new(logs, Grant::ReadLogs, owner, clock().monotonic, previous_nonce)?;
let mut target = [0; 8192];
let prepared = Query {
    query: r#"{app="worker"}"#, delay_for: 2, limit: 100, start: start_nanos,
}.prepare(logs, Limits::default(), &mut target)?;

// Privately review prepared.target(), prepared.source() and prepared.limits().
let budget = Budget {
    approval: Approval::BillableRead(cost), validity,
    max_delay_seconds: 5, timeout_seconds: 30,
};
let nonce = previous_nonce.checked_add(1).ok_or(Error::Intent)?;
let permit = session.authorize(prepared, nonce, budget)?;
let result = permit.execute_blocking(connector, clock, scratch, |event| {
    if !accept_whole_event(event) { return Flow::Reject; }
    if event.dropped_entries.is_empty() { Flow::Continue } else { Flow::Stop }
});
# let _retained = session.last_submission();
# result
# }
```

Use `permit.execute_async(...).await` with an `AsyncConnector` for a Send
future, or `permit.execute_local_async(...).await` with a `LocalConnector`
for a local future. Each call consumes the permit even if never polled.
The single-use decision binds the immutable encoded request, limits,
credential generation, project and nonce by ownership. It requires a
positive `PlanCost` within the approved ceiling. It does not create a
neutral HTTP success policy for status 101 or synthesize an HTTP 2xx.

### Inputs and delivery

1. Choose unencoded LogQL (1 through 4096 bytes) and an explicit Unix
   nanosecond start. The SDK percent-encodes once, never parses or runs
   LogQL and only accepts a neutral canonical target up to 8192 bytes.
   Control characters, `#` and backslash are not admitted. Keep URL and
   query logs disabled. Choose `delay_for` from 0 through 5 seconds and a
   positive `limit` within `Limits::entries`. All four fields go on the wire.
   Start is checked against the UTC observation at whole-second precision.
2. Select positive local limits. `message_bytes` (at most 1 MiB) determines
   the required caller scratch size. `wire_bytes` is at least that much and
   at most 8 MiB for incoming WebSocket traffic. Count up to 8192 physical
   frames, including control and continuation frames. No background reader,
   implicit read-ahead or lossy queue: one complete message per callback.
   A callback must finish within the remaining time and apply backpressure.
3. Only a complete UTF-8 JSON text message can reach the callback. Require
   the documented stream labels and timestamp/line pairs. Preserve exact
   decimal nanoseconds, repeats and original order; reject malformed,
   pre-start or overflowing timestamps. No silent sorting or deduplication.
   The [Loki tail representation](https://pkg.go.dev/github.com/grafana/loki/v3/pkg/loghttp#TailResponse)
   can omit either empty list. Require a line or an explicit drop. Do not
   ignore unknown fields, duplicates, binary frames or unrequested metadata.
   Limits per label set are 15 labels, 1024 bytes per identifier and 2048
   bytes per value. Use conventional ASCII label names. Lines are limited
   to 256 KiB. Log text, label data and timestamps are observations only.
4. `Flow::Continue` and `Flow::Stop` acknowledge the entire event including
   `dropped_entries`. `Flow::Reject` reports consumer failure without an
   acknowledgement. `Progress` distinguishes received messages, checked
   messages, accepted events, accepted lines and observed drops. Counts
   exclude unverified data and unfinished reads; a failed event can contain
   additional uncounted loss. Do not log protected fields or copies.
5. The local line limit and the combined line/drop cap apply cumulatively.
   `Stop::Limit` explicitly ends an observation when no capacity remains;
   a crossing message fails as a whole with `Error::Limit`. `Stop::Closed`
   means a normal close, `Stop::Consumer` means the visitor stopped.
   No stop reason asserts complete history.

## Trusted connector contract

Treat the connector and its WebSocket library like a credential-bearing
transport, not an untrusted plugin. Use a maintained library, not hand-coded
TLS, upgrade logic or framing. The SDK cannot audit the adapter's network
behavior. A library that cannot enforce all the following limits is unsuitable.

- Implement `Origin` on the connector and socket. Bind the independent
  configured origin and actual TLS peer via `Endpoint::verify`. Authenticate
  the exact DNS name and certificate chain using trusted TLS roots and SNI.
  Reject userinfo, aliases, origin changes and unexpected path prefixes.
  No redirects, ambient proxies, cookies, fallback hosts or connection reuse.
- Establish a fresh WSS connection. Only after peer authentication, immediately
  before the exact bodyless GET, call `Upgrade::with_authorization` once.
  Apply the scoped header to this request only; never retain or log copies.
  Configure `Upgrade::limits()` and `MAX_QUEUED_MESSAGES` before connecting.
  Disable automatic authentication and retry. Enforce `MAX_RESPONSE_HEAD_BYTES`
  (16 KiB) and report the actual head size in `Opened::response_head_bytes`.
  Validate the upgrade, connection and accept proof in the library.
  Reject compression, extensions and subprotocols. Return `Opened` only with
  an authenticated switch and `ConnectError::Status` for other final responses.
- Supply a `BlockingSocket`, `AsyncSocket` or `LocalSocket`. Enforce the
  remaining `Allowance` and supplied slice length **before** buffering or
  reassembling. Accumulate exact frame and byte counts across fragments.
  Include all control traffic, never return a partial text message and never
  skip a line. Report overflow or dropped local messages as errors. Do not
  turn abnormal closure, transport failure or EOF into `Incoming::Closed`.
  `abort` and library Drop must release resources and clear pending bytes,
  including when a partial opening or read is cancelled.
- Use the same monotonic and UTC clocks as `Observation`. Enforce hard
  `Deadline` values during DNS, TLS, upgrade and reads. Respect cancellation
  within blocking calls; wake pending async work on deadline or cancellation.
  The SDK can check between calls and on each poll, not interrupt a blocking
  adapter, a callback or an unscheduled future. Drop the future to abandon it.
  The total deadline must fit both permit validity and credential lifetime.
  The maximum handoff delay is 300 seconds after issuance.

## Failure and cleanup

- Dropping before header handoff spends the nonce but is `NotSent`. A lost
  opening after handoff is `PossiblySent` and closes the token generation.
  Only return `ConnectError::NotSent` with independent evidence of no send.
  HTTP 401/403 rejects this generation; 429 is throttling, not retry authority.
  A verified switch records 101 and releases exclusive credential admission.
  Each subsequent read, wake and visitor boundary rechecks the original
  generation without reserving it. Another dispatch can use the same
  generation while the tail is open. Rejection, revocation, expiry or
  rotation stops the tail at the next check without switching tokens.
- A failed or cancelled possibly delivered attempt blocks this session.
  Inspect `last_submission()` and independently verify cost, delivery and
  partial effects before calling `reconcile(nonce, resolution)`. Reconciliation
  cannot rearm the old permit. Never silently reconnect. Later attempts need
  a fresh decision and higher nonce, and a new session after rotation.
- The provider scrubs the target, authorization scratch and caller message
  buffer on exit, including a dropped future. It cannot scrub application
  inputs, retained copies, transport logs or operating-system buffers.
  The visitor borrows protected data; secure any necessary copies separately.

Offline evidence: `cockpit::tail::tests::log_tail_exact_wss_three_modes`.
This tests the provider boundary and mock framing observations, not live
endpoint availability, adapter interoperability or a TLS implementation.
