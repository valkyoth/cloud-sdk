# Generated Control Execution

## Wrapper Contract

The `control` feature enables `alloc` and `dep:sha2`. Inside `control`, import
`execute::{Call, Success as Reply}`. Keep the two types private to the source
bindings. Neither the operation ID nor the risk comes from untrusted input.

```text
Call<'a> {
    destination: Destination<'a>, target: RequestTarget<'a>,
    method: Method, operation: OperationId, risk: Risk, precondition: bool,
    body: Option<&'a [u8]>, binary: bool, success: Success,
}

call.plan(decision: Decision<'a>, storage: &'a mut PlanStorage)
    -> Result<Plan<'a>, PlanError>
plan.authorize(now: PermitTimestamp)
    -> Result<Dispatch<'_>, PlanError>
run.execute_blocking(client, clock, wall, body, headers)
run.execute_async(client, clock, wall, body, headers).await
run.execute_local_async(client, clock, wall, body, headers).await
    -> Result<Response<'b>, ExecuteError<T::Error>>
```

The generated binding owns the final target, request body, operation schema
and response decoder. Borrow the final immutable buffers and a fresh
`PlanStorage::new()` into `call.plan`. Return a typed wrapper around the
result. Keep that plan alive, create one `Dispatch` with `plan.authorize(clock.now())`,
and keep the dispatch handle across the call. A guard borrows **only** the two
caller-supplied response buffers. A plan or dispatch is not reusable.

```rust
use cloud_sdk::authentication::BlockingAuthenticatedTransport;
use cloud_sdk::transport::{BoundTransport, DeliveryClassified};
use cloud_sdk_scaleway::control::{ControlClient, execute::{
    Dispatch, ExecuteError, PermitClock, Response, WallClockTimestamp,
}};

fn once<'b, T: BlockingAuthenticatedTransport + BoundTransport>(
    run: &mut Dispatch<'_>,
    client: &ControlClient<'_, T>,
    clock: &impl PermitClock,
    wall: WallClockTimestamp,
    body: &'b mut [u8],
    headers: &'b mut [u8],
) -> Result<Response<'b>, ExecuteError<T::Error>>
where
    T::Error: DeliveryClassified,
{
    run.execute_blocking(client, clock, wall, body, headers)
}
```

All modes require `BoundTransport` and `T::Error: DeliveryClassified`.
Send execution uses `AsyncAuthenticatedTransport + Sync` and a `Sync` clock;
local execution uses `LocalAsyncAuthenticatedTransport` without `Sync`.
The caller supplies trustworthy permit time and wall time for HTTP date
parsing. No async runtime, clock source, automatic sleep or retry is provided.

**Reserve synchronously.** In an async wrapper construct the dispatch future
*before* returning a future that awaits and decodes it. Merely placing the
dispatch call inside an `async fn` delays reservation until first poll.

```rust
use cloud_sdk::authentication::AsyncAuthenticatedTransport;
use cloud_sdk::transport::{BoundTransport, DeliveryClassified};
use cloud_sdk_scaleway::control::{ControlClient, execute::{
    Dispatch, ExecuteError, PermitClock, Response, WallClockTimestamp,
}};
use core::future::Future;

fn reserve<'t, 'b: 't, T, C>(
    run: &'t mut Dispatch<'_>,
    client: &'t ControlClient<'_, T>,
    clock: &'t C,
    wall: WallClockTimestamp,
    body: &'b mut [u8],
    headers: &'b mut [u8],
) -> impl Future<Output = Result<Response<'b>, ExecuteError<T::Error>>> + Send + 't
where
    T: AsyncAuthenticatedTransport + BoundTransport + Sync,
    T::Error: DeliveryClassified,
    C: PermitClock + Sync,
{
    run.execute_async(client, clock, wall, body, headers)
}
```

## Authority

Use `Decision::Read` for ordinary direct reads only. For each other risk use
`Decision::Confirm { approval, remote, context, validity }`. Supply the exact
matching `Approval`: `Mutation`, `Destructive`, `BillableRead(cost)`,
`BillableMutation(cost)` or `BillableDestructive(cost)`. Prices and spending
ceilings belong in `PlanCost`. The caller must independently verify provider
state, identify the decision in `PermitContext`, and bound its validity.
`NoChange` and `Unsatisfied` always fail. `precondition: true` requires
`RemoteState::Satisfied`. The generated layer checks any additional sensitive
read consent, account fields in the request, and product-specific requirements.

`Destination::bind` checks the final target. The official control audience,
service, version, locality, organization (account), project (tenant), client
destination and actual transport endpoint must all agree. An unscoped catalog
client cannot authorize a paid or mutating operation. Non-GET operations in
this inventory cannot use the neutral direct-read path.

The policy uses the [workflow](SCALEWAY_WORKFLOWS.md) with one attempt and
`RetryEligibility::Never`. Every confirmed plan uses the neutral canonical
encoding and SHA-256 via `sha2`. No digest bytes are exposed. A present body,
including an empty body, is sensitive and has a content-type header. An absent
body has no such header. Only the source binding for `SetServerUserData` sets
`binary: true` (the raw v1 user-data PATCH with `text/plain`); other present bodies use
JSON. The credential belongs to the authenticated transport, never the plan.

Canonical scratch is fallibly allocated for the body, target and bounded
framing, then erased by core. The plan holds the protected digest in
`PlanStorage` until drop. The request owner remains responsible for erasing
its input buffers. There is no global state or implicit secret lookup.

## Responses

| Source policy | Final statuses | Body and media |
| --- | --- | --- |
| `Json200` | 200 | Nonempty JSON |
| `Json201` | 201 | Nonempty JSON |
| `Empty204` | 204 | No body or content type |
| `Json2xx` | 200, 201 | Nonempty JSON |
| `Empty2xx` | 200, 204 | No body or content type |
| `Binary200` | 200 | Octet stream, including zero bytes |

JSON requires `application/json`; the v1 Instance user-data GET requests
`text/plain` and admits `text/plain` or `application/octet-stream` only.
Both are opaque bytes, never implicit UTF-8, JSON or a download URL.
Requests and nonempty success profiles have an 8 MiB ceiling. Errors have
a separate 64 KiB ceiling, including for a 204-only operation. Provision the
larger required body buffer and up to `MAX_RESPONSE_HEADER_BYTES` of header
storage. Smaller buffers narrow what can be received.

On success, copy `response.metadata()` first: `status`, `total_count` and
`retry_after` are validated values. `response.checked().with_headers(...)`
lends retained fields, including `Link` and `Location`. The generic
[progress layer](SCALEWAY_PAGINATION.md) rejects both. Two typed Instance
catalogs discard `Link` instead. Never follow either header. Use
`response.into_checked().decode_owned(...)` for the operation's full body
schema and `view.with_request_id(...)` for the protected ID. This is a checked
HTTP result, **not** JSON syntax or schema validation, proof of remote state,
or proof that all batch elements succeeded.

**202 is incomplete.** A committed 202 returns an error with
`error.is_pending()` and `error.status() == Some(StatusCode::ACCEPTED)`,
including on wildcard contracts. It never produces a success guard or
marks a permit applied. Other unexpected statuses also remain failures.
Raw media admission permits a missing content type on a bodyless 202;
the checked policy still requires the declared media for every JSON and
binary success. If a transport rejects framing, size or media before commit,
only its failure and delivery phase are available, not an invented status.

## Provider Errors

Keep the original `ExecuteError`. `execution()` borrows the underlying
neutral error, and `ExecuteError::Permit` retains the permit disposition.
`provider()` adds evidence only for admitted 4xx/5xx responses, using
[checked observation](OBSERVED_RESPONSES.md). A transport error, uncommitted
response, policy violation or redirect never hands the decoder a raw guard.

```rust
use cloud_sdk_scaleway::control::execute::{ErrorDetail, ErrorKind, ExecuteError};
use cloud_sdk_scaleway::wire::CodecError;

fn quota<E>(error: &ExecuteError<E>) -> Result<Option<(u32, u32)>, CodecError> {
    let Some(provider) = error.provider() else { return Ok(None) };
    if provider.kind() != Some(ErrorKind::QuotasExceeded) {
        return Ok(None);
    }
    let mut usage = None;
    if let Ok(Some(document)) = provider.document() {
        document.visit_details(|detail| {
            if let ErrorDetail::Quota { quota, current, .. } = detail {
                usage.get_or_insert((current, quota));
            }
        })?;
    }
    Ok(usage)
}
```

`ProviderError::retry_after()` preserves absent, malformed, delay and HTTP
date evidence independently of `document()`. A bodyless 429 may still
provide a valid delay. A nonempty body without media yields `MissingMedia`;
an invalid JSON envelope yields `Document(CodecError)`. The bounded
[wire decoder](SCALEWAY_WIRE.md) rejects duplicate keys, trailing input and
oversized structures. A message without a type is `MessageOnly` and an
unrecognized type is `Other`. No error code is inferred from message text.

`ErrorDocument::with_text` inspects protected fields. `visit_details` lends
argument, permission, quota and legacy field-map entries. Never log the
payload, copy a secret into a diagnostic, or trust a returned URL. Failed
responses retain only the presence of a protected request ID, not its bytes.

## Delivery

After dropping a future or receiving its result, inspect `run.delivery()`.
Before transport, an invalid destination or expired authority is `NotSent`.
Cancellation after reservation, including before first poll, is conservatively
`PossiblySent`. A committed unexpected status, rejected body or malformed
success metadata is `ResponseStarted`. A generated decoder can still reject
a `Checked` response. For a confirmed operation, independently establish the
outcome and call `run.reconcile(Resolution::Applied)`, `NotApplied` or
`Partial`. Leave inconclusive cases unresolved. Neither reconciliation, a
`Retry-After` value nor `NotSent` restores this dispatch's authority.

## Sources

The [Scaleway API conventions](https://www.scaleway.com/en/developers/api)
describe control-plane statuses. The pinned [Instance v1](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml)
and [IAM](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml)
schemas specify individual successes. For common failure shapes the
[official Go SDK error definitions](https://github.com/scaleway/scaleway-sdk-go/blob/master/scw/errors.go)
distinguish standard discriminators from Instance `unknown_resource` and
`invalid_request_error`. This decoder keeps those identities separate and
does not convert free-form messages into guessed resource IDs or quota values.
The [control inventory](../provider-drift/scaleway/contracts.jsonl) is the
source for per-operation policy selection, not a runtime input.
