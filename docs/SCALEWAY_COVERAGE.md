# Scaleway coverage ledger

The [JSON Lines ledger](../provider-drift/scaleway/contracts.jsonl) is the
source denominator. A source disposition of `supported` means **required by the
reviewed scope**, not implemented in the SDK. Executable coverage is checked
separately. Do not infer either from the number of Rust modules or HTTP paths.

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

For the December inventory the public source denominator is 1,460 OpenAPI
operations plus two experimental customer-tool reads, 18 additional
Artifact Registry control operations, three stream variants, 57 S3, 28 SQS/SNS, nine registry
and 84 Cockpit method/path rows. Compatibility methods are subject to the
[provider restrictions](SCALEWAY_PROTOCOL_INVENTORY.md). The additional 137
SDK-only candidates are tracked in the [SDK supplement](SCALEWAY_SDK_SUPPLEMENT.md).
The 74 unlisted-only operations are explicitly tracked but non-callable.

Only regenerate with `--write` after reviewing both source inventories and
their diffs. The implementation check requires an exact owner, contract digest
and all three execution modes for each implemented operation; a stale partial
association is an error even in development. Source generation never writes
implementation evidence. The final gate must also exercise request and response
fixtures, permit, retry, delivery, error and workflow policy, not just compare
the ledger.
