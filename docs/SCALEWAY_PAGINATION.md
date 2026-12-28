# Scaleway pagination and throttling

`cloud_sdk_scaleway::progress` supplies single-owner, caller-driven policy.
Numbered paging, header parsing, rate gates and cursor types require no features. They use
caller-owned buffers, not a growing collection. No policy performs I/O,
discovers an endpoint, reads a clock, sleeps, redirects or retries.

## Operation mapping

Select one reviewed profile when preparing an operation. Do not select or
upgrade a profile from peer data. The [ledger](../provider-drift/scaleway/contracts.jsonl)
records each OpenAPI operation's `progress` policy. The December catalog
and Artifact Registry supplement include 270 numbered selections, 23
page-token operations and one batch `after` selection. Invoice exports
take a numbered query but yield a file: select a page deliberately, never
advance automatically by counting bytes or parsing CSV rows. Three
Instance operations page through maps; count the entries, not field names
in the parent object. Examples:

| Source | Request | Response and policy |
| --- | --- | --- |
| [Instance v1](https://www.scaleway.com/en/developers/api/instance/v1) | `page`, `per_page` | `SizeParameter::PerPage`, at most 100; `TotalSource::Header` for `X-Total-Count` |
| [IAM API keys](https://www.scaleway.com/en/developers/api/iam/api-keys) | `page`, `page_size` | `SizeParameter::PageSize`, 1..=100; `TotalSource::Body` for `total_count` |
| [Transactional Email domains](https://www.scaleway.com/en/developers/api/transactional-email/domains) | `page`, `page_size` | Explicit `PageSize::bounded(value, 1000)` on operations supporting that maximum |
| [Instance v2alpha1 user-data keys](https://www.scaleway.com/en/developers/api/instance/user-data) | `page_token`, `page_size` | `CursorKind::PageToken`, `next_page_token` and body total |
| [Generative APIs batches](https://www.scaleway.com/en/developers/api/generative-apis) | `after`, `limit` | `CursorKind::After`, `TotalSource::Absent`, `has_more` and verified `last_id`; traversal limit 1..=100 |

Use the individual locked schema for range, defaults, required fields and
nullability. `PageSize::standard` permits 1..=100. `bounded` admits an explicit
lower or higher cap up to 1000. These are local traversal bounds, not a claim
that every API supports them. Never use a zero-size query to advance.
`NumberedPager::new` starts at one. `starting_at` accepts an explicit positive
signed-32-bit page; `starting_at_bounded` takes a final inclusive `u32`
ceiling for unsigned or narrower schemas. Supplied page numbers, sizes, totals
and snapshot identifiers must already satisfy the operation's wire schema.

`TotalSource::Body` and `Header` require their named field; `Either` requires
at least one. Retain both sources when present: disagreement, overflow,
total drift and missing required totals are errors. `Optional` allows a
total from either source but fixes its presence and value from page one.
Only choose it if the protocol permits termination without a total. `Absent`
forbids both and selects short-page termination for numbered pages only. An exact full
last page needs no probe when a total exists. Without totals allow an extra
empty probe in the page, item and byte budgets. Cursor profiles use explicit
continuation evidence, not the short-page rule.

## Bound the traversal

1. Construct `RateScope` from the trusted service and nonsecret account or
   organization identity. Narrow it with `with_partition` only for a separate
   documented quota, e.g. a model. Use one shared gate per actual partition.
2. Bind `PageScope` to that rate scope, the exact operation, independently
   admitted HTTPS endpoint and a bounded unambiguous selection identity for
   resource path, region/zone, filters, order, projection and other fixed
   request inputs. Never truncate this identity or put credentials in it.
   The policy compares identities, not actual HTTP bytes. Derive and carry
   the scope with the request and its response, never from a response URL.
3. Use `PaginationLimits` for nonzero page, item and opaque-state allowances.
   Add an aggregate body byte cap with `PageLimits::new`. Optionally require or
   forbid snapshots with `with_snapshot_policy`; the default requires stable
   presence and value from the first accepted page.
4. Retain `PageObservation::HEADER_NAMES` and `RateHeaders::names()` for
   the selected rate profile. Preserve duplicate detection before folding
   header values. Treat `Link` and `Location` as sensitive. The generic
   profiles reject both, even for the same host. The typed Instance v1
   `ListServersTypes` and `ListVolumesTypes` decoders discard the observed
   advisory `Link` header without reading its contents. A `Location` still
   fails. Only local numbering and a checked `X-Total-Count` can advance
   these pages. Reject redirects, unmodeled
   body links and unsupported continuation fields in execution and decoding.
5. Before each request check the gate. `next_request(scope)?` returns an
   exclusive guard or `None` on success. Cap the transport body at the lesser
   of `remaining_bytes()` and the operation cap. Also bound decoded output,
   headers and any decompression independently. Do not transport unbounded
   data and rely on a post-decode check.
6. Observe throttle fields even on errors. For successful responses, supply
   the actual decoded list length and actual bounded body length, not an
   advertised count or `Content-Length`. Pass `with_snapshot` when applicable
   and `accept_echo` when the numbered response echoes page and size. Publish
   entries only after acceptance. A dropped or rejected guard cancels the
   traversal; it does not authorize another send.

```rust
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::pagination::PaginationLimits;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, HeaderSensitivity, ResponseHeaders};
use cloud_sdk_scaleway::progress::*;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let rate = RateScope::new(cloud_sdk::service_id!("instance"), ScopeValue::new("account-a")?);
    let endpoint = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
    let scope = PageScope::new(rate, cloud_sdk::operation_id!("list_servers"), endpoint,
        ScopeValue::new("v1/fr-par-1/servers?order=creation_date_asc")?)?;
    let limits = PageLimits::new(PaginationLimits::new(2, 3, 64)?, 96)?;
    let mut pager = NumberedPager::new(scope, SizeParameter::PerPage,
        PageSize::standard(2)?, TotalSource::Header, limits)?;
    let mut storage = [0; 128];
    let mut headers = ResponseHeaders::new(&mut storage);
    headers.try_push("X-Total-Count", b"3", HeaderSensitivity::Public)?;
    for (number, count, bytes) in [(1, 2, 58), (2, 1, 38)] {
        let request = pager.next_request(scope)?.ok_or(ProgressError::PageRange)?;
        assert_eq!(request.page().get(), number);
        assert_eq!(request.size(), ("per_page", 2));
        assert!(bytes <= request.remaining_bytes());
        let observed = PageObservation::new(scope, count, bytes, None, &headers)?;
        let progress = request.accept(observed)?;
        assert_eq!(progress.complete, number == 2);
    }
    assert!(pager.next_request(scope)?.is_none());
    assert_eq!(pager.progress().items, 3);
    assert_eq!(pager.progress().body_bytes, 96);
    Ok(())
}
```

`PageProgress` counts accepted responses (including an empty terminal page),
their entries and their body bytes. `total` covers the entire result set.
`complete` means a validated end, never a budget failure. A continuation that
would leave no request, item or byte allowance fails before counters advance.
A cancelled or rejected traversal preserves the previous counters; a wrong
scope at request admission consumes no position. Account for failed transports
and any separately permitted replay attempts outside these counters.

## Cursor handling

`CursorPager` uses the shared offset strategy only to check logical item
progress. Do not send an offset. Map `CursorRequest::kind()` and `size()`
to the source-defined names. Use `with_cursor` only inside a trusted encoder
to percent-encode one query value exactly once. Never treat a token as a URI,
raw query, path, authority or credential. Do not log, normalize or pre-decode
it. The local profile requires nonempty visible ASCII, disallows leading
`/` or `?`, and rejects `#`, backslash and `://` anywhere. Percent escapes
are literal token bytes. No URL-following variant is enabled.

For `PageToken`, map permitted absent/null terminal tokens to `None`. Do not
silently convert malformed fields to end-of-list. For `After`, verify that
`last_id` identifies the actual last returned batch. Pass `Some(has_more)`
and supply that canonical lowercase UUID as the next cursor only if true.
`Opaque` is for other reviewed single-token protocols; the mapper owns wire
names, syntax and termination evidence. A supplied flag must match token
presence. No empty page may continue. A nonempty page shorter than the
requested size may continue with a valid token.

Allocate active and transfer buffers of at least `max_state_bytes` each.
The history stores 34 bytes plus exact token length per recorded token. A
conservative bound is `max_requests * (34 + max_state_bytes)` using checked
arithmetic. No history eviction. A repeated token, a changed digest, a digest
collision or insufficient space stops the traversal. Supply a reviewed
32-byte digest of the exact input through the callback. The following digest
is precomputed for this fixture only, not a production digest implementation.

```rust
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::pagination::{CursorDigest, PaginationLimits};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, ResponseHeaders};
use cloud_sdk_scaleway::progress::*;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let rate = RateScope::new(cloud_sdk::service_id!("instance"), ScopeValue::new("account-a")?);
    let endpoint = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
    let scope = PageScope::new(rate, cloud_sdk::operation_id!("list_user_data_keys"), endpoint,
        ScopeValue::new("v2alpha1/fr-par-1/server-a/user-data")?)?;
    let limits = PageLimits::new(PaginationLimits::new(2, 2, 64)?, 256)?;
    let mut current = [0; 64];
    let mut history = [0; 196];
    let mut scratch = [0; 64];
    let mut pager = CursorPager::new(scope, CursorKind::PageToken, PageSize::standard(2)?,
        TotalSource::Body, limits, &mut current, &mut history)?;
    let fields = ResponseHeaders::new(&mut []);
    let first = pager.next_request(scope)?.ok_or(ProgressError::InvalidCursor)?;
    first.with_cursor(|token| assert!(token.is_none()));
    let mut decoded = *b"next+value=";
    let next = NextCursor::transfer_from(scope, &mut decoded, &mut scratch, limits, |bytes| {
        assert_eq!(bytes, b"next+value=");
        CursorDigest::new([
            0xcb, 0x29, 0xeb, 0x9e, 0xcf, 0x44, 0xda, 0x0d,
            0xb9, 0xd2, 0x8c, 0x77, 0x94, 0xe2, 0x86, 0x67,
            0xc7, 0x81, 0x0e, 0x44, 0x82, 0x47, 0xb2, 0xb8,
            0x07, 0x1c, 0x53, 0xb5, 0x1c, 0x52, 0xeb, 0xf7,
        ])
    })?;
    first.accept(PageObservation::new(scope, 1, 84, Some(2), &fields)?, Some(next), None)?;
    let last = pager.next_request(scope)?.ok_or(ProgressError::InvalidCursor)?;
    last.with_cursor(|token| assert_eq!(token, Some(b"next+value=".as_slice())));
    let done = last.accept(PageObservation::new(scope, 1, 68, Some(2), &fields)?, None, None)?;
    assert!(done.complete);
    drop(pager);
    assert!(decoded.iter().chain(&scratch).chain(&current).chain(&history).all(|b| *b == 0));
    Ok(())
}
```

`start_after(token, prior_items)` can seed a fresh traversal once. Use only a
trusted same-selection token and the exact positive prefix length. The seed
is recorded in history, and the prefix counts toward the full-list total,
not the new traversal's counters. This is not checkpoint restoration: prior
history, snapshot, totals and budgets are not imported. Keep the same pager
alive to preserve these checks across a pause.

Transfer consumes and clears the mutable decoded input. Token scratch clears
on drop. Active and historical bytes clear at completion, cancellation or
drop. The caller must similarly protect decoder copies, prepared targets and
other buffers outside this policy. No cleanup guarantee covers process abort,
intentionally forgotten owners or externally copied bytes.

## Rate gates

`RateHeaders::RetryAfterOnly` parses standard delay-seconds and HTTP dates.
`Generative` also admits the two independent request and token triplets from
[Generative APIs rate limits](https://www.scaleway.com/en/docs/generative-apis/reference-content/rate-limits/).
Each triplet requires `X-RateLimit-Limit-*, X-RateLimit-Remaining-*` and
`X-RateLimit-Reset-*` together, or none. Reset durations accept integer
milliseconds or seconds with up to three fractional digits. No guessed
epoch, generic reset units, mixed units or silent truncation.

`RateGate::observe_headers` validates and schedules in one call. Alternatively,
parse `RateMetadata::from_headers` to inspect `requests()`, `tokens()` and
`retry_after()`, then consume that same metadata with `gate.observe`. On a
separate parse or transport retention failure, stop and cancel the matching
gate. The optional neutral `to_quota_buckets` view rounds up to whole seconds;
the gate uses the exact millisecond reset instead.

```rust
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::rate_limit::WallClockTimestamp;
use cloud_sdk::retry::{MonotonicDuration as Duration, MonotonicInstant as Instant};
use cloud_sdk::transport::{HeaderSensitivity, ResponseHeaders};
use cloud_sdk_scaleway::progress::*;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let scope = RateScope::new(cloud_sdk::service_id!("generative"), ScopeValue::new("account-a")?)
        .with_partition(ScopeValue::new("model-a")?);
    let bounds = ScheduleLimits::new(8, Duration::new(2_000),
        Duration::new(5_000), Duration::new(30_000))?;
    let mut gate = RateGate::new(scope, bounds, Instant::new(10));
    assert_eq!(gate.check(scope, Instant::new(10))?, GateDecision::Ready);
    let mut storage = [0; 320];
    let mut fields = ResponseHeaders::new(&mut storage);
    fields.try_push("X-RateLimit-Limit-Requests", b"600", HeaderSensitivity::Public)?;
    fields.try_push("X-RateLimit-Remaining-Requests", b"0", HeaderSensitivity::Public)?;
    fields.try_push("X-RateLimit-Reset-Requests", b"250ms", HeaderSensitivity::Public)?;
    let decision = gate.observe_headers(scope, RateHeaders::Generative, &fields,
        WallClockTimestamp::new(1_700_000_000), Instant::new(20))?;
    assert_eq!(decision, GateDecision::Wait {
        until: Instant::new(270), delay: Duration::new(250),
    });
    assert_eq!(gate.check(scope, Instant::new(270))?, GateDecision::Ready);
    assert_eq!(RateGate::no_retries().max_attempts().get(), 1);
    Ok(())
}
```

- Sample wall time in Unix seconds and monotonic time in milliseconds at
  receipt. Keep the same monotonic time base for gate checks. The longest
  outstanding cooldown, `Retry-After` or exhausted bucket reset wins. A
  nonempty bucket does not itself block; the caller checks prospective costs.
- Bound accepted metadata observations (including zero waits), individual
  delay, cumulative extensions and elapsed time. Overlap is charged once;
  elapsed time includes actual work. The elapsed deadline is exclusive.
  Observation count is not transport attempt accounting. Clock rollback,
  stale dates, overflow and excessive delays stop the gate, never shorten a
  wait. Foreign observations cannot inspect or modify its schedule.
- A caller may wait outside the SDK, cancel or stop. Recheck `gate.check`
  with fresh time and scope after waiting. `Ready` means no outstanding
  cooldown, not permission to send. Neither a status code nor missing
  metadata supplies a retry permit. Use `RateGate::no_retries()` as the
  initial-attempt-only `RetryPolicy`. Only an explicit caller policy with a
  separate `cloud_sdk::retry::RetryController`, exact fingerprint and all
  applicable permits may authorize replay. Do not feed failed attempts into
  the pager or call `next_request` to repeat them.

See the neutral [pagination](PAGINATION_STRATEGIES.md),
[quota](QUOTA_AND_RETRY.md) and [retry](RETRY_AND_IDEMPOTENCY.md) contracts.
