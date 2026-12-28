# Scaleway Topics and Events: SNS-compatible AWS Query

Enable `topics = ["sigv4", "xml", "aws-query"]` for the
[topic operations](../crates/cloud-sdk-scaleway/src/topics/mod.rs) and
[shared messaging types](../crates/cloud-sdk-scaleway/src/messaging/mod.rs).
The provider stays no_std and does not require the queues feature. No new
dependencies. C56 uses C7 credentials, C9 signing, C10 buffered admission
and C13 workflow approval. The C54 control plane, callback server and
notification verification are separate concerns.

C2 inputs: `provider-drift/scaleway/protocols/inventory.json`, the decompressed
SHA-256-pinned [support table](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/topics-and-events/reference-content/topics-and-events-support.mdx),
[CLI origin](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/topics-and-events/api-cli/connect-aws-cli.mdx) and [botocore model](https://raw.githubusercontent.com/boto/botocore/90ffd2092716bd2792a7eceb0dedfb59af833496/botocore/data/sns/2010-03-31/service-2.json).
The region allowlist follows the pinned
[activation schema](https://www.scaleway.com/en/developers/api/messaging-and-queuing/sns/v1beta1/schema.yml).
The narrower C2 table takes precedence over broader AWS or console features.

## Prepare a topic inventory

```rust
use cloud_sdk_scaleway::{
    messaging::{Action, Effect, Intent, Operation, Region, Scope},
    topics::ListTopics,
};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let scope = Scope::new(Region::FrPar, "11111111-2222-4333-8444-555555555555")?;
let intent = Intent::new(scope, Action::ListTopics, Effect::Inspect)?;
let mut storage = [0; 512];
let inventory = ListTopics.prepare(intent, &mut storage)?;
assert_eq!(inventory.action(), Action::ListTopics);
assert!(!Action::SetSubscriptionAttributes.has_supported_input());
# Ok(()) }
```

To open a session, consume a `CreateSnsCredentials` response via the
[product credential handoff](SCALEWAY_MNQ.md) and select `Service::Sns`
in the [session example](SCALEWAY_QUEUES.md#open-a-session). Neither that
step nor preparation contacts Scaleway. A queue key cannot authorize this
request, even for the same project and region.

## Signing and response handoff

Follow the [shared signing, limits, failure and retry contract](SCALEWAY_QUEUES.md#signing-and-response-handoff).
Use `messaging::Session::new(scope, Service::Sns, permissions, &owner, now,
high_water)` with a separately scoped SNS access-key pair. An SQS key does
not authorize SNS even when a subscription endpoint is a queue. With
`messaging::Operation` in scope, use `request.prepare(intent, storage)`.
The intent binds the exact scope, action and effect below. Supply a fresh
nonce and a `Budget` with C13 `Approval::BillableDestructive(cost)` plus a
satisfied remote check for DeleteTopic or Unsubscribe. All other admitted
POSTs require `Approval::BillableMutation(cost)`. Review endpoint ownership
and confirmation independently before approving a subscription.

Use `submit_blocking`, `submit_async` or `submit_local_async` on the session
with a trusted authorized executor, or on its optional Rustls client. The
adapter signs POST `/` at `sns.mnq.<region>.scaleway.com`, version
`2010-03-31`, SigV4 service `sns`. It never derives the origin from an
Endpoint, ARN, token or URL in a notification. `last_submission()` survives
future cancellation. Even checked HTTP 200 without a valid model requires
external reconciliation. No automatic replay. Use
`prepared.decode(status, content_type, bytes)` only for offline fixture
decoding, not as evidence of authenticated delivery. The XML namespace
is `http://sns.amazonaws.com/doc/2010-03-31/` from the pinned model or the
[documented HTTPS spelling](https://docs.aws.amazon.com/sns/latest/api/API_ListSubscriptions.html).
Require ResponseMetadata/RequestId even on unit successes. A checked AWS Query
error is `Error::Service(Fault)`; status, media, XML and model failures are
distinct and never imply safe replay. Dropping the prepared guard clears
its scratch. Protect all external token, payload, endpoint and response copies.

## Action and field matrix

Each action is the same-named request type. The output column is the type of
`Response::value` on checked success. Permissions are alternatives, not cumulative.

| Request | Output | Explicit effect | Permission (any) |
|---|---|---|---|
| `CreateTopic` | `TopicArn` | `Configure` | CanManage |
| `DeleteTopic` | `()` | `Destroy` | CanManage |
| `ListTopics` | `Vec<TopicArn>` | `Inspect` | CanPublish or CanReceive or CanManage |
| `ListSubscriptions` | `Vec<Subscription>` | `Inspect` | CanReceive or CanManage |
| `ListSubscriptionsByTopic` | `Vec<Subscription>` | `Inspect` | CanReceive or CanManage |
| `Publish` | `Published` | `Publish` | CanPublish |
| `PublishBatch` | `Batch<PublishedEntry>` | `Publish` | CanPublish |
| `Subscribe` | `SubscriptionIdentity` | `Subscribe` | CanReceive |
| `Unsubscribe` | `()` | `Destroy` | CanReceive or CanManage |
| `GetTopicAttributes` | `TopicAttributes` | `Inspect` | CanReceive or CanManage |
| `SetTopicAttributes` | `()` | `Configure` | CanManage |
| `ConfirmSubscription` | `SubscriptionArn` | `Confirm` | None |
| `GetSubscriptionAttributes` | `SubscriptionAttributes` | `Inspect` | CanReceive or CanManage |
| `SetSubscriptionAttributes` | `Error::Unsupported` | `Configure` | CanReceive or CanManage |

C2 spellings, including annotations. **Y**: supported; **P**: restricted below;
**N**: denied; **-**: no row. Unlisted fields are not admitted.
`Action::support(Direction, field)` and `Vocabulary::support(field)` are diagnostic
lookups, not an encoding API.

| Action | Request fields | Response fields |
|---|---|---|
| `CreateTopic` | P `Attributes (map)`, Y `Name`, N `Tags.member.N (array)` | Y `TopicArn` |
| `DeleteTopic` | Y `TopicArn` | - |
| `ListTopics` | N `NextToken` | N `NextToken`, Y `Topics.member.N (array)` |
| `ListSubscriptions` | N `NextToken` | N `NextToken`, Y `Subscriptions.member.N (array)` |
| `ListSubscriptionsByTopic` | N `NextToken`, Y `TopicArn` | N `NextToken`, Y `Subscriptions.member.N (array)` |
| `Publish` | Y `Message`, Y `MessageAttributes`, Y `MessageDeduplicationId`, N `MessageGroupId`, N `MessageStructure`, N `PhoneNumber`, Y `Subject`, N `TargetArn`, Y `TopicArn` | Y `MessageId`, N `SequenceNumber` |
| `PublishBatch` | P `PublishBatchRequestEntries.member.N (array)`, Y `TopicArn` | Y `Failed.member.N (array)`, Y `Successful.member.N (array)` |
| `Subscribe` | P `Attributes (map)`, Y `Endpoint`, P `Protocol`, Y `ReturnSubscriptionArn`, Y `TopicArn` | Y `SubscriptionArn` |
| `Unsubscribe` | Y `SubscriptionArn` | - |
| `GetTopicAttributes` | Y `TopicArn` | P `Attributes (map)` |
| `SetTopicAttributes` | P `AttributeName`, Y `AttributeValue`, Y `TopicArn` | - |
| `ConfirmSubscription` | N `AuthenticateOnUnsubscribe`, Y `Token`, Y `TopicArn` | Y `SubscriptionArn` |
| `GetSubscriptionAttributes` | Y `SubscriptionArn` | P `Attributes (map)` |
| `SetSubscriptionAttributes` | P `AttributeName`, Y `AttributeValue`, Y `SubscriptionArn` | - |

### Topic attributes

- **Y**: `ContentBasedDeduplication`, `FifoTopic`, `Owner`, `SubscriptionsConfirmed`, `SubscriptionsDeleted`, `SubscriptionsPending`, `TopicArn`.
- **N**: `DeliveryPolicy`, `DisplayName`, `EffectiveDeliveryPolicy`, `KmsMasterKeyId`, `Policy`, `SignatureVersion`.

### Subscription attributes

- **N**: `DeliveryPolicy`, `FilterPolicy`, `RawMessageDelivery`, `RedrivePolicy`, `SubscriptionRoleArn`.

## Topic and publication constraints

- `TopicArn::parse` matches `arn:scw:sns:<region>:project-<uuid>:<name>`.
  `SubscriptionArn` appends one colon and a canonical, lowercase non-nil
  subscription UUID. Owners must be `project-<uuid>`. No AWS partition,
  alternate account, ambiguous alias, or cross-region identity. Compare
  the pinned Terraform provider's [ARN helpers](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/helpers_mnq.go),
  [topic recording](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/testdata/sns-topic-basic.cassette.yaml)
  and [subscription recording](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/testdata/sns-topic-subscription-basic.cassette.yaml).
  The project prefix is part of the ARN; no bare project UUID is accepted.
- Topic names use 1-256 ASCII letters, digits, hyphens or underscores with
  optional terminal `.fifo` included in the limit. FIFO requires the suffix
  and `TopicSettings::fifo = Some(true)` on creation. Attributes use
  `Attributes.entry.N.key/value`. Topic type cannot be changed afterwards.
  Only content-based deduplication can be updated, on a FIFO topic.
  Subscription counts, owner and ARN are observations. SignatureVersion is
  marked N: the provider says version 1 only. That notification setting is
  separate from request SigV4. No signature version override or unsolicited
  notification processing is implemented.
- `Publish` takes a TopicArn and `Publication`. Use a plain, nonempty
  XML-compatible UTF-8 message and optional UTF-8 subject under 100 characters,
  with no controls or line breaks. A string is always opaque message text,
  never a structured per-protocol dispatch policy. Use `Deduplication::Standard`
  for standard topics. For FIFO, use an explicit ID (1-128 printable, non-space
  ASCII bytes) or explicitly assert that content deduplication is enabled with
  `ContentBased`. Do not send MessageGroupId. Deduplication is not proof of
  subscriber delivery or a general retry permit.
- `MessageAttributes.entry.N.Name` and `.Value` use String, Number, Binary
  or String.Array. Binary is canonical padded standard Base64 and counts as
  decoded bytes. Numbers are validated without float rounding: absolute
  magnitude at most 1e9 with at most five effective fractional places.
  String.Array accepts only typed flat string, number, Boolean and null
  scalars (SDK cap 1,024 entries). No custom labels or raw JSON. The SDK
  caps attributes at 100 distinct non-reserved names. See
  [SNS attributes](https://docs.aws.amazon.com/sns/latest/dg/sns-message-attributes.html).
- `PublishBatch` uses PublishBatchRequestEntries.member.N with the same
  per-publication restrictions. One to ten entries, unique 1-80 character
  ASCII alphanumeric, hyphen or underscore IDs. The individual and aggregate
  budget is 262,144 unencoded bytes including subject and attribute sizes.
  Single Publish returns only MessageId (SequenceNumber explicitly N).
  The full batch success member admits an optional 128-bit FIFO sequence.
  Inspect every success and failure even on HTTP 200. No missing, duplicate,
  unsolicited or conflicting IDs. Acceptance does not imply delivery to
  each subscriber. Reconcile ambiguous publishes before resubmitting;
  never automatically resubmit an entire partial batch.

## Subscriptions and confirmation

- `Endpoint` selects both Protocol and Endpoint. **http** is an explicit
  plain HTTP callback, not HTTPS and never the SDK's own transport. Use
  only a trusted public callback and non-sensitive traffic. The strict input
  profile requires lowercase multi-label DNS, optional nonzero decimal port,
  canonical ASCII path and optional query. No IP literals, credentials,
  control characters, escapes, fragments or path traversal. Syntactic checks
  cannot establish DNS ownership, reachability or future resolution.
- **sqs** accepts a scoped `messaging::QueueArn`, not a queue URL. **lambda**
  uses `FunctionEndpoint::public(scope, url)` with the regional HTTPS
  `<namespace>-<function>.functions.fnc.<region>.scw.cloud` host, no port,
  path other than optional root, alias, query or fragment. Caller attests
  this is the main public function in the same project. URL syntax cannot
  prove ownership or visibility. See the [provider CLI walkthrough](https://www.scaleway.com/en/docs/topics-and-events/api-cli/topics-events-aws-cli/)
  and [endpoint constraints](https://www.scaleway.com/en/docs/topics-and-events/concepts/).
  No separate https, container, SMS or email protocol is in the pinned table.
- `Subscribe` may return `SubscriptionIdentity::Pending` for HTTP if an ARN
  was not requested. An assigned ARN can still await confirmation; it does
  not prove delivery is active. List operations validate each owner, topic,
  concrete identity, endpoint and protocol. Transitional markers cannot be
  used as ARNs. A listed endpoint is an observation, not an instruction.
- Confirm only with separate caller consent and an independently authenticated
  notification. `ConfirmSubscription` takes the expected topic and an opaque
  token (1-4,096 printable, non-space ASCII bytes), **not a URL**. Its C2
  permission row says None. This does not select unsigned transport; keep
  the SNS product binding. Never follow SubscribeURL, UnsubscribeURL or
  SigningCertURL. On lost replies, reconcile subscription state before
  another subscribe, confirmation, unsubscribe or delete. No automatic retry.
- All five subscription attribute names are N. Subscribe omits the map;
  GetSubscriptionAttributes checks an empty Attributes container and rejects
  any entry. SetSubscriptionAttributes is represented for capability checks:
  `Action::has_supported_input()` is false and preparation returns
  `Error::Unsupported` before encoding anything. The unrestricted value
  row cannot make a request valid without an admitted required name.
  The older recordings above contain readback fields such as
  `EffectiveDeliveryPolicy` and `RawMessageDelivery` outside the current
  C2 allowance. Their identity format is evidence, not permission to
  admit those fields. Such responses fail closed pending a support-table
  revision. No live compatibility claim is made.

## Offline verification

Run `cargo test --locked -p cloud-sdk-scaleway --features topics`.
See [matrix](../crates/cloud-sdk-scaleway/tests/messaging_matrix.rs),
[envelopes](../crates/cloud-sdk-scaleway/tests/messaging.rs),
[administration](../crates/cloud-sdk-scaleway/tests/topics.rs),
[publication](../crates/cloud-sdk-scaleway/tests/topics_publish.rs) and
[subscriptions](../crates/cloud-sdk-scaleway/tests/topics_subscriptions.rs).
[Signed dispatch](../crates/cloud-sdk-scaleway/tests/messaging_submit/topics.rs)
covers every executable action in all three modes, partial results, a C9
oracle signature, cross-product rejection, invalid approvals, auth rejection
and cancelled confirmation. All test fixtures are synthetic and offline.
