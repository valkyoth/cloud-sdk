# Checked Responses and Provider Errors

Use `CheckedResponseGuard::with_headers(|headers| ...)` to inspect headers
after a checked success, or `with_borrowed(|view| ...)` to inspect body and
headers together. Both lend the transport-retained fields only for the
duration of the closure. Return an owned value, not a reference into storage.

For provider errors, append a synchronous callback to the ordinary arguments
of `execute_blocking_observed`, `execute_async_observed` or
`execute_local_async_observed`. All three are available on `PreparedRequest`
and on a consuming `PermitAttempt`. A permit still takes the clock first.
The callback runs **at most once** on admitted 4xx/5xx responses, and the
operation **still fails**. Existing `execute_*` methods are unchanged.

## Decode Once

The callback takes `TransportResponse<'_, '_>` by value, borrowed from the
response owner. Capture the typed decoder result and examine it **alongside**
the execution error. An absent observation is not the same as a malformed
provider payload. Preserve both the status and the original failure.

```rust
use cloud_sdk::authentication::BlockingAuthenticatedTransport;
use cloud_sdk::operation::{CheckedResponseGuard, PreparedExecutionError, PreparedRequest};
use cloud_sdk::rate_limit::{RetryAfter, RetryAfterError, WallClockTimestamp};
use cloud_sdk::transport::{BoundTransport, StatusCode, TransportResponse};

struct Failure<E, D> {
    execution: PreparedExecutionError<E>,
    provider: Option<D>,
}

fn read<'b, T, D>(
    request: PreparedRequest<'_>,
    transport: &T,
    body: &'b mut [u8],
    headers: &'b mut [u8],
    decode: impl for<'r> FnOnce(TransportResponse<'r, 'b>) -> D,
) -> Result<CheckedResponseGuard<'b>, Failure<T::Error, D>>
where
    T: BlockingAuthenticatedTransport + BoundTransport,
{
    let mut provider = None;
    let result = request.execute_blocking_observed(transport, body, headers, |view| {
        provider = Some(decode(view));
    });
    result.map_err(|execution| Failure { execution, provider })
}

struct ServiceError<E> {
    status: StatusCode,
    detail: E,
    retry_after: Result<Option<RetryAfter>, RetryAfterError>,
}

fn decode_error<E>(
    view: TransportResponse<'_, '_>,
    now: WallClockTimestamp,
    decode_detail: impl FnOnce(StatusCode, &[u8]) -> E,
) -> ServiceError<E> {
    let retry_after = view.headers().get("retry-after")
        .map(|field| RetryAfter::parse(field.value(), now))
        .transpose();
    ServiceError {
        status: view.status(),
        detail: decode_detail(view.status(), view.body()),
        retry_after,
    }
}
```

Supply `|view| decode_error(view, now, decode_detail)` as the decoder, with
`decode_detail` selecting the operation's schema by status and returning an
owned result. Generic media admission does not validate JSON syntax, service
error codes, rate fields or pagination totals. Do not log bodies, identifiers
or untrusted header values. The caller owns cleanup of any explicit copies.

For a permit, keep `PermitExecutionError` (including its disposition) in
place of `PreparedExecutionError`. Await async calls before reading the
captured value. Send-async requires a `Sync` transport and a `Send` observer;
local-async permits local captures. The callback never awaits or owns a raw
guard. No method schedules a retry or follows a redirect.

## Independent Bounds

Use a 2xx-only `ResponsePolicy` and a separate `RawResponsePolicy`. For
example, a bodyless 204 success and JSON errors up to 4096 bytes can use:

```rust
use cloud_sdk::transport::{HeaderName, MediaType, RawResponsePolicy, ResponseMediaPolicy};

let names = [
    "content-type", "x-request-id", "x-total-count", "retry-after",
    "link", "location", "x-service-field",
].map(|name| HeaderName::new(name).expect("static header name"));
let raw = RawResponsePolicy::new(
    0, 4096,
    ResponseMediaPolicy::Forbidden,
    ResponseMediaPolicy::Required(&[MediaType::JSON]),
    &names, 0,
).expect("static operation policy");
assert_eq!(raw.max_body_bytes(), 4096);
```

Provision body storage for the larger status-class limit and bounded header
storage for the admitted fields. Select only required names using the existing
raw-policy allowlist and count limits. Retain `content-type` for required
media: checking it on the wire does not make it available for later checking.
Include service-specific rate fields as needed. Retain `link` and `location`
when a progress decoder must reject them; they never authorize continuation.

`RequestIdPolicy::Protected` and `Retain` require `x-request-id` admission.
On either path the ID is removed from ordinary header lookup. `Discard`
clears it; otherwise inspect it with `view.with_request_id(...)`. A checked
success can use `retain_metadata_into` only under `Retain`. There is no
retention handle for an observed failure.

## Failure Semantics

- The usual authorization, endpoint, transport and commit checks run first.
  Their failures never trigger the observer, including a transport failure
  after staged or committed bytes. Cancellation is not delivery evidence.
- The normal success policy remains authoritative. Informational responses,
  redirects and unexpected or invalid successes never trigger observation.
- For a committed 4xx/5xx, the observer requires valid request-ID handling,
  admitted retained names, the error body limit, no body on HEAD and the
  configured error media policy. Invalid evidence suppresses the callback.
  A committed error always returns `UnexpectedStatus` with `ResponseStarted`.
- Permit execution remains `PendingReconciliation` for this delivery phase,
  including on 429. A retry delay is not proof of non-application. See
  [execution permits](EXECUTION_PERMITS.md) and the
  [raw HTTP executor](RAW_HTTP_EXECUTOR.md).
