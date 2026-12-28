# Scaleway coverage ledger

The [JSON Lines ledger](../provider-drift/scaleway/contracts.jsonl) is the
source denominator. A source disposition of `supported` means **required by the
reviewed scope**. It is not proof of implementation. The separate execution
check replays all 1,762 such contracts in three modes. Do not infer either
measure from the number of Rust modules or HTTP paths.

See the [service index](SCALEWAY_SERVICES.md) for the implemented interfaces
and the [Rust projection audit](SCALEWAY_PROJECTIONS.md) for required fields,
null handling, representations and product-specific restrictions.

```sh
python3 scripts/check_scaleway_coverage.py
python3 scripts/test-scaleway-coverage.py
python3 scripts/check_scaleway_coverage.py --show account/v3/ProjectApi/ListProjects
python3 scripts/check_scaleway_coverage.py --require-complete
```

The first command rebuilds the exact ledger from both offline inventories.
`--show` expands one entry to the full named declaration graph. A declaration
is addressed by operation ID plus its JSON pointer. References retain
their edges and shared declarations expand once per operation, including
recursive types. Requiredness, absent versus nullable, item types, alternatives,
formats, defaults, numeric limits, enum variants, deprecation, source descriptions,
method, path, authority, locality, auth, statuses, headers and media types
participate in the fingerprint. Generated code samples are not a wire contract.
Upstream AWS shapes and provider restrictions have separate addresses. An
unsupported upstream option cannot be admitted by its shape alone.

Each required operation has exactly one checkpoint owner. NATS belongs to 52,
not the general messaging control-plane checkpoint. Checkpoint 23 supplies S3
shared infrastructure; 24-27 own the operations. AI streaming variants have a
separate `/sse` suffix and owner 74. Authentication, transport and codec
checkpoints are prerequisites, not duplicate product owners.

For the December inventory the source denominator includes 1,460 listed
OpenAPI operations and 142 experimental customer contracts: two unlisted
customer-tool reads, 18 [Artifact Registry](SCALEWAY_SDK_SUPPLEMENT.md)
control operations and 122 [other SDK contracts](SCALEWAY_SDK_EXPERIMENTAL.md).
The three distinct streaming variants, 57 S3, 28 SQS/SNS, nine registry
and 84 Cockpit method/path rows make 1,783 candidate contracts. Compatibility
methods are subject to [provider restrictions](SCALEWAY_PROTOCOL_INVENTORY.md).
`SetSubscriptionAttributes` has no writable input. It stays in the ledger
as `no-supported-input` and does not count towards executable coverage.
The [Cockpit route table](SCALEWAY_COCKPIT.md) identifies 19 combinations
without a matching upstream route. These remain `no-upstream-route`;
they are not aliases for actions on other resources. A new handler or
changed provider table needs a fresh review. Of the 57 query/admin rows
with matching contracts, 55 expand to 68 buffered actions. [Remote Read](SCALEWAY_REMOTE_READ.md)
and [log tail](SCALEWAY_LOG_TAIL.md) have separate wire profiles.
The [ingestion profile](SCALEWAY_INGESTION.md) covers seven HTTP rows
with 21 tested representations. The native `TraceService/Export` route
is gRPC, not another HTTP method: it remains `native-grpc`. With these
21 explicit exclusions the executable denominator is **1,762**.
The 74 unlisted-only operations are explicitly tracked but non-callable.
The experimental review also identifies 15 non-customer or excluded SDK
operations beyond the 53 superseded regional load-balancer methods.

Each supported control-plane and generative contract includes a pinned
[operation-risk decision](SCALEWAY_RISKS.md). The three SSE variants inherit
the decision of the corresponding operation. Changes to required authority
invalidate old execution evidence even with identical paths and payloads.

Only regenerate with `--write` after reviewing both source inventories and
their diffs. The implementation check requires an exact owner, contract digest
and all three execution modes for each implemented operation; a stale partial
association is an error even in development. Source generation never writes
implementation evidence. The final gate must also exercise request and response
fixtures, permit, retry, delivery, error and workflow policy, not just compare
the ledger.

The [control execution report](../provider-drift/scaleway/control-execution.jsonl)
records each generated control contract's exact digest and the names of its
successful tests. `python3 scripts/check_scaleway_control_execution.py` runs
the transport fixtures and compares all three modes separately to that report.
The test harness records a hit only after checking the exact exchange, decoding
the typed response and consuming the expected request. A negative fixture
alone never counts. After reviewing a change, use `--write` to record passing
fixtures. Only static test names and schema IDs are emitted; no credentials,
paths, bodies or provider data are included. These are offline tests, not
evidence of access to a live customer account.

`python3 scripts/check_scaleway_protocol_execution.py` replays the
[Object Storage](SCALEWAY_STORAGE.md), [Registry](SCALEWAY_REGISTRY.md),
[Queues](SCALEWAY_QUEUES.md), [Topics and Events](SCALEWAY_TOPICS.md),
[Cockpit](SCALEWAY_COCKPIT.md) and [Generative APIs](SCALEWAY_GENERATIVE.md)
exercises in independent test processes.
The Registry checks bind the action to the reviewed method and path, not
just to a set of names. The Generative fixtures verify the actual request's
impact, cost, precondition and no-retry policy against the source review.
None of these test descriptors grants runtime authorization.
The inventory joins reviewed operation digests from the Rust descriptors
to the source ledger. Each independent producer must account for its
entire set. Duplicate contributions, mismatched versions and skipped
or unrecognized tests are errors. `--require-complete` replays the
control and data-plane fixtures before testing the full denominator.
This combined check is mandatory in `scripts/check_scaleway_features.sh`.
