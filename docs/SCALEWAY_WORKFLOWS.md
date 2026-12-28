# Scaleway operation workflows

## Minimal generated API

Use `cloud_sdk_scaleway::workflow` with the provider's `SCALEWAY_PROVIDER_ID`
constant. No additional feature or dependency is required.
From the reviewed source descriptor construct
`OperationPolicy::new(service_id, operation_id, method, metadata)`. The last
argument is the same `cloud_sdk::operation::OperationMetadata` used to
prepare the operation. Bind the **final** `PreparedRequest` with its
`with_operation_id` set. Do not reconstruct policy by inspecting the request.

```rust
use cloud_sdk::authentication::BlockingAuthenticatedTransport;
use cloud_sdk::operation::{CheckedResponseGuard, PermitClock, PreparedRequest};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified};
use cloud_sdk_scaleway::workflow::{Confirmation, OperationPolicy};

fn dispatch<'b, T>(
    descriptor: OperationPolicy, prepared: PreparedRequest<'_>,
    decision: Confirmation<'_>, canonical: &mut [u8],
    clock: &impl PermitClock, transport: &T, body: &'b mut [u8], headers: &'b mut [u8],
) -> Result<CheckedResponseGuard<'b>, Box<dyn core::error::Error>>
where
    T: BlockingAuthenticatedTransport + BoundTransport,
    T::Error: DeliveryClassified + 'static,
{
    let bound = descriptor.bind(prepared)?;
    let mut plan = bound.confirm(decision)?.exact(canonical)?;
    let mut permit = plan.authorize(clock.now())?;
    let attempt = permit.begin(clock.now())?;
    Ok(attempt.execute_blocking(clock, transport, body, headers)?)
}
```

For an ordinary, non-billable inventory read the entire path is
`descriptor.bind(prepared)?.read()?.execute_blocking(transport, body, headers)`.
For sensitive request bodies replace `.exact(canonical)?` with
`.digest(scratch, digest_output, hasher)?`. The output owns cleanup until
the plan drops. Do not automatically fall back to another representation.

| Mode | Consuming call on `attempt` | Transport (also `BoundTransport`) |
| --- | --- | --- |
| Blocking | `execute_blocking(clock, transport, body, headers)` | `BlockingAuthenticatedTransport` |
| Send | `execute_async(clock, transport, body, headers).await` | `AsyncAuthenticatedTransport + Sync` |
| Local | `execute_local_async(clock, transport, body, headers).await` | `LocalAsyncAuthenticatedTransport` |

Reads use the same names without `clock`. The clock is `&impl PermitClock`
(also `Sync` for Send). All methods return the core `CheckedResponseGuard`
on success. Keep the generated decoder associated with the originating
operation. The response and response-header buffers must outlive the guard.
Use `with_borrowed` or `decode_owned`. A checked HTTP response is not a
decoded success, completed task, postcondition or per-item success.

The core's checked interface at this checkpoint does not expose arbitrary
response headers or a raw error body. Unexpected statuses and policy failures
are typed errors. Operations needing additional error decoding or retained
headers need a compatible neutral checked-execution extension. Do not send a
second request, manually classify delivery or bypass permit execution to
recover those fields.

The short example propagates errors and drops the single-use authority.
In an executor keep `plan` and `permit` in the caller's scope through
dispatch, cancellation and reconciliation. Use the concrete errors below;
`Box` in this consumer example is not needed by the provider. Reserve the
attempt **before** constructing the future to observe unpolled cancellation.

```rust
use cloud_sdk::authentication::{AsyncAuthenticatedTransport, LocalAsyncAuthenticatedTransport};
use cloud_sdk::operation::{CheckedResponseGuard, PermitClock, PermitExecutionError};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified};
use cloud_sdk_scaleway::workflow::Attempt;

async fn send<'b, T>(
    attempt: Attempt<'_, '_>, clock: &(impl PermitClock + Sync), transport: &T,
    body: &'b mut [u8], headers: &'b mut [u8],
) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>
where
    T: AsyncAuthenticatedTransport + BoundTransport + Sync,
    T::Error: DeliveryClassified,
{
    attempt.execute_async(clock, transport, body, headers).await
}

async fn local<'b, T>(
    attempt: Attempt<'_, '_>, clock: &impl PermitClock, transport: &T,
    body: &'b mut [u8], headers: &'b mut [u8],
) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<T::Error>>
where
    T: LocalAsyncAuthenticatedTransport + BoundTransport,
    T::Error: DeliveryClassified,
{
    attempt.execute_local_async(clock, transport, body, headers).await
}
```

## Risk and confirmation

`bind` requires the Scaleway provider, exact service, operation ID, method
and complete metadata (including retry eligibility and request-ID policy).
The source compiler must own the method/path/field mapping, authentication
and response policy, permitted authorities, risk, and per-operation retry
contract. Wire method alone does not classify risk. Model state-changing
reads and one-time actions by their effect. The core admits ordinary reads
only on GET/HEAD here. Do not mark an unapproved POST as a read.

| Core impact | `NoKnownCost` | `MayIncurCost` |
| --- | --- | --- |
| `ReadOnly` | `read()` | `Approval::BillableRead(cost)` |
| `Mutation` | `Approval::Mutation` | `Approval::BillableMutation(cost)` |
| `Destructive` | `Approval::Destructive` | `Approval::BillableDestructive(cost)` |

Use `descriptor.risk()` to display or enforce the decision required, not to
silently construct the approval. Only the matching variant works. The last
column uses core `CostPermit` after checking the exact impact as well.
Billable reads change the reviewed spending commitment. A zero price,
exceeded ceiling or an unconfirmed charge cannot obtain cost authority.
Use exact scaled units and a short validity interval. This is a local limit
on the reviewed price, not a guarantee of remote billing or aggregate spend.

```rust
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::operation::{CurrencyCode, PermitContext, PermitTimestamp, PermitValidity, PlanCost};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use cloud_sdk_scaleway::workflow::{Approval, Confirmation, RemoteState, WorkflowScope};

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let endpoint = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
    let scope = WorkflowScope::new(endpoint, ScopeValue::new("project-a")?)?
        .with_organization(ScopeValue::new("organization-a")?);
    let price = PlanCost::new(CurrencyCode::new("EUR")?, 2, 125, 150)?;
    let at = PermitTimestamp::from_seconds;
    let validity = PermitValidity::new(at(100), at(120))?;
    // Fixture only. Supply fresh observations and an explicit caller decision.
    let _decision = Confirmation::new(
        scope, PermitContext::new(b"review/fixture-7/resource-a/revision-4")?, validity,
        Approval::BillableDestructive(price), RemoteState::Satisfied,
    );
    Ok(())
}
```

- Bind the exact admitted HTTPS endpoint and the organization (neutral
  account) and/or project (neutral tenant). Prefer `WorkflowScope::from_destination`
  with trusted configuration. Use `WorkflowScope::organization` for organization-only
  operations. Required authentication dimensions must match. Review scope
  may be narrower than the credential. This is not a replacement for
  authentication checks, remote IAM authorization or endpoint admission.
- `require_remote_check()` on a permit-requiring descriptor demands
  `RemoteState::Satisfied`. `Unchecked` means no observation is claimed;
  `Unsatisfied` and `NoChange` always refuse confirmation. This is a caller
  assertion, not a local test of remote state. Use provider conditionals and
  fresh resource reads where supported. Include observed revision, target,
  invocation, issuer context and other preconditions in the unambiguous bounded
  `PermitContext`; the enum alone does not bind those values.
- Review the **original** parameters and final wire request before confirming.
  The core binds exact target, headers, body, endpoint, account, tenant,
  context, price, validity and repetition inputs. `begin_for(&candidate, now)`
  additionally compares the source descriptor, remote assessment, service,
  authentication, response and replay policies and core fingerprint of a
  separately built candidate. It never substitutes the candidate request.
  Compare the same fingerprint representation. Keep the same plan alive;
  building a new confirmation constitutes a new caller decision.
- `Review::digest` accepts `&impl cloud_sdk::retry::FingerprintHasher` from
  the caller. Use an admitted collision-resistant implementation, never a
  checksum or a detached digest. Keep borrowed inputs protected. Requests
  marked `with_required_authorization_evidence` need their own typed evidence
  adapter; neither generic review path can bypass that requirement.
- Supply Unix seconds via `PermitClock` at issuance, reservation and dispatch.
  Expiry is exclusive and backward clock movement closes authority. Scope and
  price changes require a fresh review. The SDK reads no system clock.

## Delivery and replay

`WorkflowError` is local validation. Fingerprint creation returns
`PlanFingerprintBuildError`; permit transitions return `ExecutionPermitError`.
Reads return `PreparedExecutionError<E>`. Permitted dispatch returns
`PermitExecutionError<E>`: inspect `execution()` and `disposition()` and
retain the original permit. The wrapper keeps its own recovery tokens.
Never infer the delivery phase from a generic timeout or HTTP code.

| Evidence | Follow-up |
| --- | --- |
| `Delivery::Unattempted` | No reservation yet. Check the permit state before work. |
| `Failed(NotSent)` | No applied effect from this attempt. Only `Recoverable` allows explicit `recover_not_sent(now)`. |
| `Failed(PossiblySent)` or `Failed(ResponseStarted)` | Reconcile before any repetition. This includes failed response policy checks. |
| Dropped attempt, unpolled or cancelled future | Conservatively uncertain. No recovery token is delivered; reconcile and close, not rearm. |
| `Checked` | Authority spent. Check decoded result, tasks and all items. A decode failure is not proof of non-application. |
| `Reconciled(resolution)` | A conclusive provider read was recorded. No follow-up send is implicit. |

```rust
use cloud_sdk::operation::{ExecutionPermitError, PermitIdempotencyKey, PermitTimestamp};
use cloud_sdk_scaleway::workflow::{Permit, Resolution};

// Only call after a fresh, operation-specific read of the exact target.
fn reconcile(
    permit: &mut Permit<'_>, observed: Option<Resolution>,
    explicit_replay_key: Option<PermitIdempotencyKey<'_>>, now: PermitTimestamp,
) -> Result<(), ExecutionPermitError> {
    let pending = permit.reconciliation()?;
    match (observed, explicit_replay_key) {
        (Some(Resolution::NotApplied), Some(key)) => pending.rearm_not_applied(key, now),
        (Some(outcome), _) => {
            pending.resolve(outcome); // Applied, partial or not applied; no replay.
            Ok(())
        }
        (None, _) => Err(ExecutionPermitError::ReconciliationRequired),
    }
}
```

Both descriptor and confirmation default to a single attempt. Repetition
requires all of the following:

1. Core metadata permits `RetryEligibility::ExplicitPolicy`. Non-idempotent
   operations cannot opt in. Mark a request `with_replayable_body()` only
   when it is an immutable byte-for-byte snapshot.
2. The source descriptor explicitly selects `with_replay(ReplayPolicy::RecoverNotSent)`
   or `ReconcileThenRetry`. The latter allows both recovery paths.
3. The caller separately selects `Confirmation::with_replay(Replay::NotSent(budget))`
   or `Replay::Reconciled(budget, key)` with at least two attempts including
   the initial send. The key is fresh caller-supplied entropy, not an automatic
   wire idempotency header. Map any required wire key before preparation.
4. Only the matching owner can rearm its current generation within validity
   and budget. `rearm_not_applied` additionally checks the original plan and
   exact key. It asserts proof, not a local inference. A timeout, missing
   object in an eventually consistent list or a partial batch is not proof.
   The caller separately applies scheduling, attempt and elapsed-time limits,
   then explicitly reserves another attempt. No method loops or sleeps.

## Tasks and batches

`WorkflowKey::new(descriptor, scope, selection)` identifies one invocation.
Use a bounded, nonsecret, unambiguous selection including resource, locality
and invocation identity. Keep it with the original operation and independently
correlate responses. Provider-returned links and unknown statuses never grant
authority to issue a request.

Use `TaskKey::from_task` and `TaskObservation::from_task` for validated
`cloud_sdk::async_resource::AsyncTask` responses. Identity includes the
creation time, ID and kind. When timestamps are absent, use `TaskKey::new`
and `TaskObservation::new` with the **actual** response ID, kind, status and
error list. Never synthesize timestamps. Map unsupported provider states to
`TaskState::Unknown`. A success with errors or unfinished steps is contradictory.

```rust
use cloud_sdk::action_polling::{
    ActionPollLimits, ActionPollStep, ExponentialBackoff, PollRequestStep, ProgressPolicy,
};
use cloud_sdk::async_resource::AsyncResourceStatus;
use cloud_sdk::retry::{MonotonicDuration as Duration, MonotonicInstant as Instant};
use cloud_sdk_scaleway::workflow::{TaskKey, TaskObservation, TaskState, TaskWaiter};

fn poll_once(key: TaskKey<'_>, observed: TaskKey<'_>) -> Result<(), Box<dyn core::error::Error>> {
    let bounds = ActionPollLimits::new(8, Duration::new(500), Duration::new(3000), Duration::new(5000))?;
    let backoff = ExponentialBackoff::new(Duration::new(100), Duration::new(500), 2)?;
    let mut waiter = TaskWaiter::new(key, bounds, ProgressPolicy::Nondecreasing,
        Instant::new(0), backoff);
    assert_eq!(waiter.next_request(key, Instant::new(0))?, PollRequestStep::Request);
    // Prepare, authenticate and decode one source-defined status read here.
    let running = TaskState::Known(AsyncResourceStatus::Running);
    let response = TaskObservation::new(observed, running, &[])?;
    assert!(matches!(waiter.observe(response, Instant::new(5))?, ActionPollStep::Delay(_)));
    assert_eq!(waiter.cancel(Instant::new(6))?, PollRequestStep::Cancelled);
    Ok(())
}
```

Only `PollRequestStep::Request` admits the next poll. Apply the operation's
rate gate independently, then recheck time after waiting. Only
`ActionPollStep::Complete` means success. `Failed(TaskStop::WaitingForInput)`
means caller intervention, not remote failure. A stopped waiter never cancels
the remote task. Use fresh monotonic milliseconds consistently; cancellation,
deadline, rollback and poll exhaustion cannot imply completion.

```rust
use cloud_sdk::async_resource::AsyncResourceId;
use cloud_sdk_scaleway::workflow::{Batch, ItemOutcome, WorkflowKey};

fn partial(key: WorkflowKey<'_>) -> Result<(), Box<dyn core::error::Error>> {
    let first = AsyncResourceId::new("one")?;
    let second = AsyncResourceId::new("two")?;
    let input = [first, second];
    let mut slots = [None; 2];
    let mut batch = Batch::new(key, &input, &mut slots)?;
    batch.record(key, second, ItemOutcome::Applied)?;
    let report = batch.finish()?;
    assert_eq!(report.summary().uncertain, 1);
    assert!(!report.summary().all_applied());
    assert!(report.items().map(|(id, _)| id).eq(input));
    Ok(())
}
```

Use explicit source IDs or reviewed stable input positions. The local cap is
`MAX_BATCH_ITEMS` (1024); enforce smaller operation bounds first. A duplicate,
unrequested ID or wrong workflow invalidates the report. Record explicit
applied, rejected, pending and uncertain items. Missing items remain unresolved
unless `finish_with_delivery` receives proven `NotSent`. Unknown cancellation
is `PossiblySent`. Report items follow request order. Outcome slots are
cleared on drop; borrowed evidence and source buffers remain caller-owned.
Reconcile each uncertain item and poll pending tasks before any separate,
freshly approved follow-up. Never replay a partially applied batch wholesale.

See [execution permits](EXECUTION_PERMITS.md), [retry and idempotency](RETRY_AND_IDEMPOTENCY.md)
and [Scaleway scheduling](SCALEWAY_PAGINATION.md) for the adjacent contracts.
