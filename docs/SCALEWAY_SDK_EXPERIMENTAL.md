# Experimental customer control methods

**Review date: 2026-12-28.** This is a supplemental source denominator,
not a claim that Scaleway officially supports direct HTTP calls, that
any account can use them, or that cloud-sdk implements them. The 2026-12-28
review includes corroborated customer operations as explicitly experimental.
Billing v2, DataViz v1alpha1 and VPS v1 are not aliases for other products.

The [operation table](../provider-drift/scaleway/experimental/review.md)
lists every contract ID, verb, template, status, owner, review code and
both upstream source lines. Its second table gives the restrictions and
evidence for each code. The [machine-readable index](../provider-drift/scaleway/experimental/index.json)
records the same decisions and the C3 entries, filenames and canonical
schema hashes (sorted compact JSON before the final newline).

## Source boundary

Start with the unmodified C1 inventory (documentation build `v1.9503.0`)
and [Go comparison](SCALEWAY_SDK_SUPPLEMENT.md). The 1,657 generated Go
requests contain 1,449 catalog matches, 18 separately reviewed Artifact
Registry operations and 53 deprecated regional LB operations. This leaves
**137** SDK-only requests. The comparison's original `unresolved` labels
stay intact. Neither these classifications nor this supplement alter C1.

All 137 match the [pinned Python client](https://github.com/scaleway/scaleway-sdk-python/tree/39bcd4445c87f6c4d66e0f9f293434580f2269de/scaleway-async/scaleway_async)
and [pinned Go client](https://github.com/scaleway/scaleway-sdk-go/tree/38737a87b19ff8b28890d249267979fbbcd2b663/api)
by method and path, ignoring only placeholder spelling. SDKs may share a
generator, so agreement is corroboration, not independent evidence of
deployment, official support, current availability or entitlement. No
account, profile, credentials, resource endpoint or live test was used.

| Owner | Experimental contracts | Count |
| --- | --- | ---: |
| 16 | IAM federation metadata parsing only | 1 |
| 17 | Billing v2 budgets, alerts, notifications and electronic addresses | 16 |
| 19 | Legacy Instance block migration plan and apply | 2 |
| 20 | Instance Spot start and deprecated Autoscaling logs | 2 |
| 31 | Legacy VPC custom-route propagation | 1 |
| 34 | Edge Services endpoint, search and configuration checks | 12 |
| 36 | Zoned LB IP transfer to IPAM | 1 |
| 39 | Dedibox reads (28), VPS reads (6) | 34 |
| 40 | Dedibox changes (25), VPS changes (6) | 31 |
| 64 | DataViz managed Grafana deployment control | 19 |
| 68 | Secret Manager metadata, tags and types | 3 |

**Excluded: 15, with no owner or emitted operation.** Four Jobs methods
say they are for the console. The Domain console search and diagnostic
`ServiceInfo` are not customer control operations. Both K8s methods
explicitly target the node installer. The Instance setter is unexported
in Go and underscored in Python. Platform credential issuance and five
WebAuthn lifecycle methods are outside this review. A user or password
on a customer's managed deployment or VPS is resource administration,
not an API for logging into the Scaleway platform. Sensitive inputs still
require restricted handling. These are scope decisions, not assertions
that other callers cannot reach the endpoints.

The 74 unlisted-only catalog operations, two separately corroborated
unlisted reads, test service, Resource v1 model, superseded Reseller,
and cross-language coverage audit are not inputs to the 122 admissions.
Do not enumerate raw OpenAPI files as extra catalog rows.

## Offline use

Prerequisites are the C1 parser and inventory, Git, the first SDK bundle,
and the existing [client archive reader](../scripts/scaleway_clients.py).
After placing all three evidence directories under `provider-drift/scaleway/`,
run from the repository root:

```sh
python3 scripts/check_scaleway_inventory.py
python3 scripts/scaleway_clients.py
python3 scripts/scaleway_sdk_surface.py
python3 scripts/scaleway_sdk_experimental.py
python3 -W error scripts/test-scaleway-sdk-experimental.py
python3 scripts/scaleway_sdk_experimental.py --regenerate /tmp/scw-experimental-candidate
diff -ru provider-drift/scaleway/experimental /tmp/scw-experimental-candidate
```

`--control DIR` selects an alternate copy of the exact raw inventory and
its sources for the generator or tests. The generator also accepts `--sdk
DIR` for the first Go bundle. `--regenerate NEW_DIR` requires a nonexistent
destination; use `--evidence DIR` to check an existing candidate. The
default command reconstructs all 18 schemas, the index and the table,
then requires exact bytes and membership. There is no network mode.

For C3, append these pairs **once** to the existing Artifact Registry
supplement in `scaleway_scope.reviewed`, passing the raw inventory, not
the classified result:

```python
from scaleway_sdk_experimental import experimental_schemas

supplements = [(artifact | {"experimental": True}, model)]
supplements.extend(experimental_schemas(control, DIRECTORY, SDK))
return classify(control, report, read_routes()), supplements
```

Each entry sets `experimental=True` and C3's source-in-scope disposition
`supported`. The graph also records `x-sdk-stage`, `x-direct-http-support`,
`x-review` and `x-preconditions` per operation. The 122 entries contribute
5,986 reachable declarations; 32 use page and size and one uses a page
token. The classified control total including the earlier supplements is
1,687 contracts: 1,605 in scope (142 experimental), 74 unlisted-only,
eight private. This does not count data-plane contracts. Rebuild the C3
ledger explicitly after integration. No execution links are created.

## How projection works

- [Static Python reader](../scripts/scaleway_sdk_ast.py): `read_source`
  verifies each pinned `api.py`, `types.py` and `marshalling.py`. Only
  static ASTs are used, with a 256 KiB source cap, 32,000 nodes and depth
  48 per file. No imported SDK module, annotation, default expression or
  decorator is executed. Unknown request layouts, type expressions, URL
  interpolation, codec keys and ambiguous routes fail closed.
- [Go/Python reconciliation](../scripts/scaleway_sdk_wire.py): require
  agreement on method, path, parameter placement, body target, response
  decoder, reachable field names, types and enum values. Go supplies
  numeric widths, JSON tags and empty-enum defaults. Each API receiver's
  advertised region or zone list is preserved, not treated as actual
  capacity. Path `IPID` on the zoned LB transfer uses Python's `ip_id`.
- [Review](../scripts/scaleway_sdk_review.py): match an exact package,
  receiver, method name and verb. A new route, disappearance, change of
  audience, missing decision or unconsumed review blocks regeneration.
  [Projection](../scripts/scaleway_sdk_experimental.py) binds the raw
  control digest and the first comparison, then emits only selected
  operations. Validate refreshed evidence separately before changing pins.
- Runtime bridge definitions are **reviewed translations**, not additional
  files fetched on replay. The index records SHA-256 digests for Python
  [Money](https://github.com/scaleway/scaleway-sdk-python/blob/39bcd4445c87f6c4d66e0f9f293434580f2269de/scaleway-core/scaleway_core/bridge/money.py),
  [ScwFile](https://github.com/scaleway/scaleway-sdk-python/blob/39bcd4445c87f6c4d66e0f9f293434580f2269de/scaleway-core/scaleway_core/bridge/scwfile.py)
  and [ServiceInfo](https://github.com/scaleway/scaleway-sdk-python/blob/39bcd4445c87f6c4d66e0f9f293434580f2269de/scaleway-core/scaleway_core/bridge/serviceinfo.py)
  from the supplied pinned tarball. The matching
  [Go definitions](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/scw/custom_types.go)
  have Git blob ID `0f1ec3d4667582dc8e3661578b9331b25fe41278` in the C1 tree.

## Implementation caveats

- The 249 parameters include required path fields and repeated-key query
  slices. Fifty requests serialize JSON, including four explicit empty
  objects. Some Dedibox DELETEs carry JSON lists, unlike the two Artifact
  Registry repeated-key DELETEs. Preserve the actual binding. Of 122
  methods, 98 decode a model. As in the first supplement, `2XX` is the
  SDK success range, not a specific response code or per-operation error
  catalog. A missing target does not prove a 204.
- Request requiredness describes **client construction**, not a validation
  guarantee from the service. Require the path, non-optional Python
  inputs and non-omitted Go body keys. Some optional Python fields are
  serialized by Go or filled from client defaults. Preserve explicit
  absence versus empty collections, zero and false. Resolve organization,
  project, region and zone explicitly. Do not silently use a profile.
  `x-go-json`, `x-go-type`, `x-python-type` and `x-python-required` retain
  evidence where the clients differ. Response pointers can be null; no
  blanket server-side requiredness follows from a Go value type.
- Go's explicit exactly-one groups are stronger than Python's at-most-one
  helper. Preserve the stricter groups as `allOf` of `oneOf` constraints
  on JSON objects; enforce `x-exactly-one-query` for VPS server listing.
  No organization query is invented for `BrowseSecrets` despite its prose.
  The two optional Instance v1 `srn` fields on `Volume` and `Snapshot`
  exist only in Go and carry `x-evidence: go-only`.
- Use signed 64-bit money units and signed, sign-consistent nanos despite
  Python's float annotation. Preserve unsigned 64-bit counts, sizes and
  integer IDs. JSON file content is base64, not an unrestricted raw
  download. Bound it before decoding. `x-sensitive` is an additional hint,
  never a claim that other fields or entire payloads are safe to log.
- [Dedibox linking](https://www.scaleway.com/en/docs/dedibox-scaleway/service-definition/dedibox-scaleway-linking/)
  closed to new links on 2025-10-28. Existing linked account features
  such as IPv6, RPN and invoice access do not establish entitlement for
  every project, the VPS API or unlinked accounts.
- Instance block migration is hidden from the catalog. The
  [Block Storage FAQ](https://www.scaleway.com/en/docs/block-storage/faq/)
  describes snapshot conversion, not these two routes as a supported
  management API. Require legacy eligibility, a plan and matching
  `validation_key` before applying; Python requires that key even though
  Go tags it `omitempty`. Do not switch to a different migration workflow.
- Preserve the irreversible boundary on VPC custom-route propagation and
  zoned LB IP transfer. Verify authority, explicit intent and uncertain
  delivery before any future mutation implementation. The restrictions
  in this review are evidence for implementers, not executable permits.
