# Scaleway Queues: SQS-compatible AWS Query

Enable `queues = ["sigv4", "xml", "aws-query"]` for the
[queue operations](../crates/cloud-sdk-scaleway/src/queues/mod.rs) and
[shared messaging types](../crates/cloud-sdk-scaleway/src/messaging/mod.rs).
The provider stays no_std with alloc. No additional dependencies. The C54
control plane and credential acquisition remain separate.

C2 inputs: `provider-drift/scaleway/protocols/inventory.json`, the decompressed
SHA-256-pinned [support table](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/queues/reference-content/queues-support.mdx),
[CLI origin](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/queues/api-cli/connect-aws-cli.mdx) and [botocore model](https://raw.githubusercontent.com/boto/botocore/90ffd2092716bd2792a7eceb0dedfb59af833496/botocore/data/sqs/2012-11-05/service-2.json).
The SQS model advertises JSON with awsQueryCompatible; use its member types
and constraints, but follow Scaleway's AWS Query rows and
[Query XML examples](https://docs.aws.amazon.com/AWSSimpleQueueService/latest/APIReference/API_CreateQueue.html).
No JSON fallback. The region allowlist follows the pinned
[activation schema](https://www.scaleway.com/en/developers/api/messaging-and-queuing/sqs/v1beta1/schema.yml).

## Open a session

With `control,queues`, consume the [checked creation response](SCALEWAY_MNQ.md)
directly. Keep the owner available for local revocation. Select the reviewed
region and project independently, never from a returned queue URL. The
permission bits passed to `Session` are the ones checked against the grant.

```rust
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};
use cloud_sdk_scaleway::{
    control::{ControlResponse, mnq::v1beta1::sqs::CreateSqsCredentials},
    credentials::{AccessKeyPair, Credentials},
    identity::{ProjectId, Region},
    messaging::{self, Scope, Session},
    wire::aws_query::Service,
};

fn open<'a>(
    issued: ControlResponse<CreateSqsCredentials>,
    project: ProjectId<'a>,
    audience: &'a mut [u8],
    lifetime: CredentialLifetime,
    now: CredentialTimestamp,
    high_water: u64,
) -> Result<(Credentials<'a, AccessKeyPair>, Session<'a>), Box<dyn std::error::Error>> {
    let scope = Scope::new(messaging::Region::FrPar, project.as_str())?;
    let (owner, grants) = issued.into_messaging_credentials(
        project, Region::FrPar, audience, Some(lifetime), now,
    )?;
    let session = Session::new(scope, Service::Sqs, grants, &owner, now, high_water)?;
    Ok((owner, session))
}
```

Opening a session makes no network call. For example, prepare an inventory
request with a management credential (a publish-only grant cannot list queues):

```rust
use cloud_sdk_scaleway::{
    messaging::{Action, Effect, Intent, Operation, Region, Scope},
    queues::ListQueues,
};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let project = "11111111-2222-4333-8444-555555555555";
let scope = Scope::new(Region::FrPar, project)?;
let intent = Intent::new(scope, Action::ListQueues, Effect::Inspect)?;
let mut storage = [0; 512];
let inventory = ListQueues { prefix: Some("jobs") }.prepare(intent, &mut storage)?;
assert_eq!(inventory.action(), Action::ListQueues);
drop(inventory);
assert_eq!(storage, [0; 512]);
# Ok(()) }
```

## Signing and response handoff

The [sealed operation API](../crates/cloud-sdk-scaleway/src/messaging/prepared.rs)
accepts only typed operations. This is the contract for the
[submission session](../crates/cloud-sdk-scaleway/src/messaging/session.rs)
and [transport handoff](../crates/cloud-sdk-scaleway/src/messaging/execute.rs).

1. Choose a trusted `Scope` (project UUID and Paris or Amsterdam). The C7
   owner is a `Credentials<AccessKeyPair>` admitted independently against
   `scope.destination(service)?.authentication(&mut audience)?.credential_scope()?`.
   Use the activated product credential, not an IAM API key or another
   product's key. Do not infer this credential scope from a request, URL or
   notification. Keep the scope storage alive. See [credentials](SCALEWAY_CREDENTIALS.md).
2. `Session::new(scope, service, permissions, &owner, monotonic_now, high_water)`
   captures a validated generation. Supply the three independent permission
   bits, not an inferred IAM hierarchy. Keep a single owner of the sequence.
   Use 0 for a new stream. Persist the high-water mark and any unresolved
   delivery across process/session replacement; the SDK provides no global
   nonce registry or automatic persistence.
3. Independently authorize the exact action and effect with
   `Intent::new(scope, action, effect)`. Import `messaging::Operation` and
   call `request.prepare(intent, request_storage)`. No arbitrary parameters,
   custom authority, URL-based routing, unsigned fallback or raw submission.
   The form begins with Action and Version, then sorted one-based fields.
   The SDK caps prepared forms at 4096 fields and 8 MiB. Treat `body()` as
   sensitive. The guard clears the entire scratch buffer on drop.
4. Supply a consuming `Budget` with [C13](SCALEWAY_WORKFLOWS.md)
   `approval: Approval::BillableDestructive(cost)` for delete, purge and
   acknowledgement (including batches and unsubscribe), or
   `Approval::BillableMutation(cost)` for other POSTs. Use an independently
   estimated positive `PlanCost` and ceiling, not a service price assertion.
   Set `remote: RemoteState::Satisfied` after independently checking the
   destructive precondition. Other calls allow `Unchecked` too. Stale,
   unsatisfied or no-change reviews never dispatch. This is not a remote
   compare-and-set. Also include UTC
   `PermitValidity`, max issuance-to-handoff delay (0-900 seconds), running
   timeout (1-900 seconds), and separate request/response byte caps up to
   8 MiB. XML errors are additionally capped at 64 KiB. Provide `Scratch`
   with at least the response limit and 140 header bytes. A trusted probe
   returns fresh `Observation { monotonic, utc, cancelled }` values from one
   observation, using the credential owner's clock base. No clock is inferred.
   The validity and credential windows must cover the timeout at admission.
5. Call `session.submit_blocking(&executor, prepared, nonce, budget, probe, scratch)`,
   `submit_async` (Send) or `submit_local_async` (including non-Send probes).
   The trusted executor must implement the matching authorized raw HTTP trait,
   `DeliveryClassified` errors, exact bound HTTPS origin, independent hard
   timeouts, one attempt, framing/encoding limits and no redirects. With
   `blocking-rustls` or `async-rustls`, consume the session with
   `blocking_rustls(total_seconds, connect_seconds)` or `async_rustls(...)`.
   Call the same submit methods on the resulting typed client without an
   executor argument. The native total (1-300 seconds) must equal the budget
   timeout and bound the nonzero connect timeout. No network is needed for
   client construction. The async adapter needs its supported runtime for I/O.
6. Each admitted submission spends a strictly increasing nonzero `u64` nonce,
   including a new future dropped before polling. It binds the neutral
   single-attempt cost plan with credential generation, byte limits, delay
   and timeout. It is not a wire field, replay token or deduplication ID.
   The neutral SDK conservatively treats these POSTs as mutations or
   destructive changes for permit purposes. The action table separately
   classifies inspections. All rows are cost-gated and non-retrying.
7. The buffered adapter shares [C10](SCALEWAY_TRANSFERS.md) request, field,
   credential scope and transport admission with transfers. C13 owns final
   dispatch and observes bounded XML errors. The adapter reserves
   the C7 generation and uses its one-shot [C9 signer](SCALEWAY_SIGNING.md)
   on POST `/` and the exact `application/x-www-form-urlencoded` body. It
   checks the actual endpoint again at open and hands Authorization separately
   to the bound executor. Transport creates Host from that identity. No
   detached authorization, query-string credentials or S3-only headers.
   `Prepared::decode` remains available for offline typed fixture validation;
   it cannot submit anything and does not attest a response's origin.

A successful submit returns `Response<T::Output>` for generic `T: Operation`.
`last_submission()` distinguishes NotSent, PossiblySent and ResponseStarted,
records observed status and completion, and survives future drop. Probe
cancellation is cooperative: async checks run on polling, not by spawning a
timer. Wake or drop pending futures for prompt cancellation. Blocking I/O
cannot be preempted by a callback; enforce the executor timeout. Expired
results are not handed out as successes. A known pre-send failure completes
the generation. A denied credential, 401/403 or unclassified dispatch dropped
after handoff closes it. Re-admit a fresh session after explicit rotation.
On uncertainty, even inspection can incur a charge. Further submissions are
blocked until `acknowledge_reconciliation(action, nonce, resolution)` records
external evidence (`workflow::Resolution::{Applied, NotApplied, Partial}`).
`Submission::delivery` is the C13 HTTP outcome: even `Delivery::Checked`
can require reconciliation after malformed XML or late completion.
This does not restore credentials or repeat the request. Caller inputs and
transport copies remain caller responsibilities. `Protected` redacts Debug
and clears owned text on drop; `with_text` is explicit access.

Success requires HTTP 200, text/xml or application/xml (optional UTF-8 charset),
the exact action response and result (no result for unit), reviewed namespace,
and ResponseMetadata/RequestId. Duplicate singletons, unexpected fields, wrong
scope and uncorrelated results fail. The [wire XML schema](SCALEWAY_WIRE.md)
enforces 8 MiB, 16,384 elements, depth 12, 512 KiB per text field before
stricter model limits. Resource lists have an SDK cap of 1,000; no implicit
pagination or truncation. An AWS Query ErrorResponse on HTTP 200 or 4xx/5xx
becomes `Error::Service(Fault { status, kind, sender })` after validation.
Remote error text is not included. Other status, media, XML and model failures
remain explicit. A protocol error is not proof of non-delivery.

No automatic retries. Use `Action::requires_reconciliation(DeliveryPhase)` for
ambiguous failures including cancellation, timeout, lost response and invalid
XML. NotSent allows a new independently authorized attempt. After PossiblySent
or ResponseStarted, reconcile every non-inspection effect before a new attempt.
For inspection reconcile cost before considering a fresh request. A fault category or
HTTP status alone does not grant permission to retry. Check every batch entry,
even on 200: one unique ID per input, exactly one corresponding outcome in
input order. Missing, unknown and duplicate IDs invalidate the entire result;
never blindly replay the batch. `Outcome::Failed` exposes the protected code,
optional message and sender-fault flag, not a retry instruction.
Use `Failure::kind()` for the same `FaultKind` classification as top-level
service faults. Distinguish invalid inputs, denied access, stale receipts,
missing resources, conflicts, quota limits, unsupported operations, throttling,
server failures and unclassified codes. None of these overrides the observed
delivery phase.

For queues, use `Service::Sqs` from `wire::aws_query`, version `2012-11-05`,
host `sqs.mnq.<region>.scaleway.com`, signing service `sqs` and namespace
`http://queue.amazonaws.com/doc/2012-11-05/`. Do not send requests to QueueUrl.

## Action and field matrix

Each action is the same-named request type. The output column is the type of
`Response::value` on checked success. Permissions are alternatives, not cumulative.

| Request | Output | Explicit effect | Permission (any) |
|---|---|---|---|
| `CreateQueue` | `QueueUrl` | `Configure` | CanManage |
| `ReceiveMessage` | `Vec<Delivery>` | `Receive` | CanReceive |
| `SendMessage` | `Sent` | `Publish` | CanPublish |
| `SendMessageBatch` | `Batch<Sent>` | `Publish` | CanPublish |
| `ListQueues` | `Vec<QueueUrl>` | `Inspect` | CanManage |
| `DeleteMessage` | `()` | `Acknowledge` | CanReceive |
| `DeleteMessageBatch` | `Batch<()>` | `Acknowledge` | CanReceive |
| `DeleteQueue` | `()` | `Destroy` | CanManage |
| `GetQueueUrl` | `QueueUrl` | `Inspect` | CanPublish or CanReceive or CanManage |
| `GetQueueAttributes` | `QueueAttributes` | `Inspect` | CanPublish or CanReceive or CanManage |
| `SetQueueAttributes` | `()` | `Configure` | CanManage |
| `ChangeMessageVisibility` | `()` | `Visibility` | CanReceive or CanManage |
| `ChangeMessageVisibilityBatch` | `Batch<()>` | `Visibility` | CanReceive or CanManage |
| `PurgeQueue` | `()` | `Destroy` | CanManage |

C2 spellings, including annotations. **Y**: supported; **P**: restricted below;
**N**: denied; **-**: no row. Unlisted fields are not admitted.
`Action::support(Direction, field)` and `Vocabulary::support(field)` are diagnostic
lookups, not an encoding API.

| Action | Request fields | Response fields |
|---|---|---|
| `CreateQueue` | P `Attribute (map)`, Y `QueueName`, N `Tag` | Y `QueueUrl` |
| `ReceiveMessage` | P `AttributeName.N (array)`, Y `MaxNumberOfMessages`, Y `MessageAttributeName.N`, Y `QueueUrl`, N `ReceiveRequestAttemptId`, N `VisibilityTimeout`, Y `WaitTimeSeconds` | P `Message.N.Attribute`, Y `Message.N.Body`, Y `Message.N.MD5OfBody`, Y `Message.N.MD5OfMessageAttributes`, Y `Message.N.MessageAttribute`, Y `Message.N.MessageId`, Y `Message.N.ReceiptHandle` |
| `SendMessage` | N `DelaySeconds`, Y `MessageAttribute (map)`, Y `MessageBody`, Y `MessageDeduplicationId`, N `MessageGroupId`, N `MessageSystemAttribute`, Y `QueueUrl` | Y `MD5OfMessageAttributes`, Y `MD5OfMessageBody`, N `MD5OfMessageSystemAttributes`, Y `MessageId`, Y `SequenceNumber` |
| `SendMessageBatch` | Y `QueueUrl`, P `SendMessageBatchRequestEntry.N (array)` | Y `BatchResultErrorEntry.N (array)`, P `SendMessageBatchResultEntry.N (array)` |
| `ListQueues` | N `MaxResults`, N `NextToken`, Y `QueueNamePrefix` | N `NextToken`, Y `QueueUrl.N (array)` |
| `DeleteMessage` | Y `QueueUrl`, Y `ReceiptHandle` | - |
| `DeleteMessageBatch` | Y `DeleteMessageBatchRequestEntry.N (array)`, Y `QueueUrl` | Y `BatchResultErrorEntry.N (array)`, Y `DeleteMessageBatchResultEntry.N (array)` |
| `DeleteQueue` | Y `QueueUrl` | - |
| `GetQueueUrl` | Y `QueueName`, Y `QueueOwnerAWSAccountId` | Y `QueueUrl` |
| `GetQueueAttributes` | P `AttributeName.N (array)`, Y `QueueUrl` | P `Attribute (map)` |
| `SetQueueAttributes` | P `Attribute (map)`, Y `QueueUrl` | - |
| `ChangeMessageVisibility` | Y `QueueUrl`, Y `ReceiptHandle`, P `VisibilityTimeout` | - |
| `ChangeMessageVisibilityBatch` | Y `QueueUrl`, P `ChangeMessageVisibilityBatchResultEntry.N (array)` | - |
| `PurgeQueue` | Y `QueueUrl` | - |

### Queue attributes

- **Y**: `All`, `ApproximateNumberOfMessages`, `ApproximateNumberOfMessagesNotVisible`, `ContentBasedDeduplication`, `CreatedTimestamp`, `FifoQueue`, `MaximumMessageSize`, `MessageRetentionPeriod`, `QueueArn`, `ReceiveMessageWaitTimeSeconds`, `RedrivePolicy`, `VisibilityTimeout`.
- **N**: `ApproximateNumberOfMessagesDelayed`, `DeduplicationScope`, `DelaySeconds`, `FifoThroughputLimit`, `KmsDataKeyReusePeriodSeconds`, `KmsMasterKeyId`, `LastModifiedTimestamp`, `Policy`, `RedriveAllowPolicy`, `SqsManagedSseEnabled`.

### Message attributes

- **Y**: `All`, `ApproximateReceiveCount`, `MessageDeduplicationId`, `SequenceNumber`, `SenderId`, `SentTimestamp`.
- **N**: `ApproximateFirstReceiveTimestamp`, `AWSTraceHeader`, `MessageGroupId`.

## Queue and delivery constraints

- `QueueUrl::parse` requires exactly
  `https://sqs.mnq.<region>.scaleway.com/project-<uuid>/<queue>`.
  Project IDs are lowercase, non-nil, hyphenated UUIDs. No userinfo, port,
  host alias, case folding, slash normalization, escapes, query or fragment.
  `QueueOwnerAWSAccountId` when present must be the same `project-<uuid>`.
  `QueueArn::parse` matches `arn:scw:sqs:<region>:project-<uuid>:<queue>`.
  Responses from create/get additionally match the requested name; lists
  match the prefix and reject duplicate URLs. The URL is a **body value**.
  The [official Terraform queue fixture](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/testdata/sqs-queue-basic.cassette.yaml)
  confirms this exact URL and ARN account format. It uses JSON, not evidence
  of Query protocol acceptance. We reuse the [endpoint policy](SCALEWAY_ENDPOINTS.md)
  to compare independently built queue targets and scoped ARNs.
- Names are 1-80 ASCII letters, digits, underscore or hyphen including the
  optional terminal `.fifo` suffix in the length. Creating a FIFO requires
  both the suffix and `fifo: Some(true)`. Type cannot be changed afterwards.
  Content-based deduplication is a FIFO setting. Use `Deduplication::Standard`
  for standard messages, or `Id` (1-128 printable, non-space ASCII bytes)
  or explicit `ContentBased` on FIFO. The caller must know that content-based
  deduplication was enabled. Never invent a MessageGroupId or assume delivery
  exactly once. Optional sequence numbers are checked as 128-bit FIFO values.
- `QueueSettings` emits `Attribute.N.Name/Value` for supplied settings only.
  [Provider ranges](https://www.scaleway.com/en/docs/queues/how-to/create-manage-queues/):
  1,024-262,144 bytes, retention 60 seconds to 14 days (1,209,600 seconds),
  wait 0-20 seconds and queue visibility 1-43,200 seconds. Updates must be
  nonempty. Counters, creation timestamp and ARN are read-only. Select
  `AttributeName::All` alone or specific names; omitted selects no fields.
  ApproximateNumberOfMessagesNotVisible includes previously delivered messages
  until deletion, even after visibility expires, per C2.
- `Redrive::Set` validates a different dead-letter queue of the same type,
  project and region, with maxReceiveCount 1-1,000
  ([queue concepts](https://www.scaleway.com/en/docs/queues/concepts/)).
  The embedded JSON schema is closed: deadLetterTargetArn and maxReceiveCount
  only; count may be returned as decimal text or integer. No arbitrary policy.
  `Redrive::Clear` sends the empty value on update. Existence, cycles beyond a
  direct self-link and service-side state changes cannot be proven locally.
- Individual messages require a nonempty XML-compatible UTF-8 body and at
  most 262,144 unencoded bytes including attribute names, types and values.
  Use up to ten unique non-reserved attributes, with optional custom labels
  (1-249 UTF-8 bytes, no controls).
  Values are String, validated decimal Number (38 significant digits,
  absolute nonzero magnitude 1e-128 to 1e126), or canonical padded standard
  Base64 for Binary. Size counts decoded binary bytes. No String.Array for SQS.
  [Attribute reference](https://docs.aws.amazon.com/AWSSimpleQueueService/latest/SQSDeveloperGuide/sqs-message-metadata.html).
  MD5 fields are protected **reports**: 32 hex characters normalized to lowercase,
  not recomputed or treated as cryptographic proof. No new digest code.
- Send/delete/visibility batches require 1-10 distinct IDs (1-80 ASCII
  letters, digits, underscore or hyphen), no repeated receipt handles, and
  at most 1 MiB aggregate unencoded send payload. C2 labels a visibility
  **request** row ResultEntry and omits the response rows. The
  [Query example](https://docs.aws.amazon.com/AWSSimpleQueueService/latest/APIReference/API_ChangeMessageVisibilityBatch.html)
  and pinned input use ChangeMessageVisibilityBatchRequestEntry.N for
  Id, ReceiptHandle, optional VisibilityTimeout. Checked outputs use
  ChangeMessageVisibilityBatchResultEntry and BatchResultErrorEntry.
- `ReceiveMessage` affects visibility even on cancellation. Max messages
  1-10 (omitted means one), explicit wait 0-20 seconds. The adapter must
  allow the poll plus bounded transport overhead, including the queue default
  when `wait_time_seconds()` returns None. Empty results are valid. System
  attributes use `MessageField`; user selectors accept explicit names,
  `prefix.*`, or a single `All` or `.*`. Returned fields must be selected.
  Inspect each `Delivery.message` result separately. A payload validation
  error preserves that delivery's receipt and the other messages. Invalid
  XML structure, excessive counts and missing, invalid or repeated receipts
  still reject the whole response. No message is automatically acknowledged.
  The receipt, not MessageId, authorizes deletion or visibility changes.
  Prefer the checked receipt; `Receipt::from_handle` is for previously
  persisted opaque data with an independently established queue binding.
  A stale handle is never automatically refreshed or retried.
- `Visibility::Release` sends zero. `Visibility::Current` requires the checked
  `QueueVisibility` from GetQueueAttributes on the same queue. Refresh stale
  observations before use. After uncertain receive or release, expect possible
  redelivery; make processing idempotent. Inspect queue settings before
  retrying configuration. Never automatically repeat a purge or deletion.

## Offline verification

Run `cargo test --locked -p cloud-sdk-scaleway --features queues`.
See [matrix](../crates/cloud-sdk-scaleway/tests/messaging_matrix.rs),
[envelopes](../crates/cloud-sdk-scaleway/tests/messaging.rs),
[lifecycle](../crates/cloud-sdk-scaleway/tests/queues.rs),
[settings](../crates/cloud-sdk-scaleway/tests/queues_attributes.rs),
[send](../crates/cloud-sdk-scaleway/tests/queues_send.rs) and
[delivery](../crates/cloud-sdk-scaleway/tests/queues_delivery.rs).
The [submission fixtures](../crates/cloud-sdk-scaleway/tests/messaging_submit.rs)
exercise all 14 actions in all three modes using synthetic C7 material. The
ListQueues signature uses the independent C9 oracle. Cancellation, stale
credentials, swapped endpoints, nonce, clock, authorization, error and
response bounds are tested without contacting live product APIs.
