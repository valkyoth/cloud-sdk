# Scaleway Control Schema Supplements

Review of the 2026-12-30 pinned sources. This is a **generator-only**
projection. Do not feed it into source inventory, risk, drift or coverage
fingerprints. No resource requests, SDK execution, credential access, new
archive, support decision or lockfile change is involved.

## Use

```python
from scaleway_supplement_types import enriched
from scaleway_control_wire import body_groups, file_modes, query_plan

# For each entry, original in check_scaleway_coverage.schemas(control),
# after filtering to supported control interfaces other than OpenaiApi:
schema = enriched(entry, original)
for row in entry["operations"]:
    query = query_plan(entry, schema, row)
    files = file_modes(entry, schema, row)
    op = schema["paths"][row["path"]][row["method"].lower()]
    # Lower op against schema. Use body_groups(node) on resolved object models.
    # Run risk.effect against original and its *original* operation instead.
```

Call the hook once per original document. It returns the identical object
for excluded or unaffected inputs, or an independent deep copy when
changing fields. Treat unchanged inputs as read-only. Reapplying to a
projected document is an error. The underlying offline parser must already
be built, as for C3. CLI and tests do this with Cargo `--locked --offline`.

```sh
python3 -B -W error scripts/scaleway_supplement_types.py
python3 -B -W error scripts/scaleway_supplement_types.py --show functions/v1beta1/Api/CreateCron
python3 -B -W error scripts/scaleway_supplement_types.py --list
python3 -B -W error scripts/test-scaleway-supplement-types.py
```

`--list` emits one canonical JSON line **for every operation**, including
unaffected ones. `inventory()` returns the same data keyed by C3 identity.
The keys of `changes` and entries of `empty` are C3 field-graph addresses.
Shared components are counted once per reachable operation, not once per
use of a reference. `query` and `files` describe wire details separately.
The inventory includes Generative APIs consumption limits, not the
OpenAI-compatible operations or the separate data-plane protocols.

## Findings

98 eligible documents, 1,591 operations. 50 documents changed; 308 operations
reach at least one changed node. Counting physical declarations separately
from reachable uses prevents a shared field from looking like multiple gaps.

| Projection | Physical | Reachable uses | Distinct operations |
| --- | ---: | ---: | ---: |
| Nullable array `items` | 122 | 146 | 112 |
| Typed `map` | 88 | 243 | 143 |
| Deliberate `open-map` | 10 | 22 | 16 |
| `base64` byte strings | 45 | 51 | 39 |
| `scalar` protobuf wrappers | 5 | 25 | 25 |
| Time-series `point` | 4 | 5 | 5 |
| Total changes | 274 | 492 | 308 (union) |
| Verified empty objects, unchanged | 179 | 444 | 249 |

Each changed node carries `x-scaleway-type-evidence` with the exact
`original` declaration, change category, source, declaration and basis.
This is non-wire evidence. Do not recursively lower annotations. The
[reader](../scripts/scaleway_supplement_sdk.py) verifies the existing Go
archive against the pinned tree and binds operations by method and path.
The [projection](../scripts/scaleway_supplement_types.py) checks per-document
digests covering the reviewed paths, original declarations, replacements
and provenance, including the intentional empty messages.

- All 125 missing item declarations are string lists; three are nested
  inside map values. Preserve the array's nullability separately from
  property presence, null elements and an empty list. This covers tags,
  deletion IDs, IP prefixes, claims, command arguments, headers and more.
  Instance v1 `SetVolume.tags` lacks a direct generated method. Its
  [official Volume component](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml)
  and Go `Volume.Tags` agree; the basis explicitly says `volume-sibling`.
- All 67 maps with untyped `additionalProperties: true` and 31 other
  placeholder maps now have a concrete `additionalProperties` schema.
  Placeholder keys are not literal fields. Preserve referenced models and
  enums; the referenced definitions already exist. String-to-string,
  string-to-uint32, optional lists of strings, maps of nested models and
  nullable map wrappers are distinct. Kubernetes `user_data` values are
  base64 strings (Go `map[string][]byte`).
- The Audit Trail `AccountFolderInfo` response marker is empty in the
  [pinned TypeScript definitions](https://github.com/scaleway/scaleway-sdk-js/blob/bdcf7d6b598465431a728b81a165c58b21ffa861/packages_generated/audit_trail/src/v1alpha1/types.gen.ts#L305)
  and the schema, but missing from the older Go lock. The generator checks
  that exact response type and field against the archived declaration.
- 100 empty request bodies have only non-JSON members or no fields in the
  Go request type; the SDK sets the body. The other 79 empty components
  are genuine empty structs including marker alternatives. Preserve `{}`
  where required. Do not treat either category as arbitrary JSON.

## Rust lowering

Check these two markers **before** generic `Object` and `List` lowering:

- `x-open-json: true` occurs only on the **value** of a string-keyed map,
  with the original object type retained. Treat the marked position as a
  bounded structured JSON value, not as an empty record or raw JSON text.
  Enforce depth, byte, key, element and allocation bounds, duplicate key
  rejection and strict JSON numbers. It may include scalars and null.
  The only admitted fields are Functions and Containers v1beta1
  `Cron.args` (create, update, output), IoT v1 twin `data` (put, patch,
  output), and Audit Trail `Event.request_body`. Go uses `*scw.JSONObject`
  and Python `dict[str, Any]`. Container process arguments are string
  arrays, including in v1beta1. They are **not** dynamic JSON.
- `x-time-series-point: true` marks `scaleway.std.TimeSeries.Point`.
  Decode an exact two-item tuple [RFC 3339 timestamp, finite number].
  The [TypeScript decoder](https://github.com/scaleway/scaleway-sdk-js/blob/bdcf7d6b598465431a728b81a165c58b21ffa861/packages/client/src/scw/custom-marshalling.ts#L74)
  supplies order; official schemas declare an array with a non-nullable
  timestamp-or-number element choice. The
  [Python bridge](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-core/scaleway_core/bridge/timeseries.py)
  instead expects an object. Do not silently admit that second shape.
  Affected: Bare Metal server, RDB instance, Redis cluster and IoT device
  and hub metrics.

For inline Go byte fields and file envelopes use JSON base64 strings.
Do not base64 twice. Five protobuf components documenting `{value: ...}`
instead of the SDK scalar wire form are corrected across 17 field uses:
Bare Metal and Key Manager `BytesValue`, Kubernetes and RDB `FloatValue`
and Billing `DoubleValue`. Go pointer types and Python/TypeScript direct
scalar assignments agree. Presence and nullability remain independent.

## Choices and query

[Wire helpers](../scripts/scaleway_control_wire.py) operate on individual
resolved objects or complete operation rows. `body_groups(node)` returns
`exclusive` (zero or one) and `mandatory` (exactly one), each a list of
field-name lists. Apply them separately per containing object. Detect
conflicts rather than taking the first value as the SDK resolvers do.
Never count a null as a selected alternative. Do not turn `false` into
absence. Do not require all members; do preserve mandatory singletons
such as Serverless Jobs v1alpha2 `CreateTrigger.cron_config`.

The 228 body `x-one-of` groups comprise 203 optional and 25 explicitly
mandatory groups. Another 22 mandatory groups come from projected
`allOf/oneOf` clauses. Matching Go declarations exist for 249 of 250;
IAM `CheckPermissionsRequest.Permission` has no matching generated Go
model. Generic Go comments say "must" even for optional sets, so the
documented constraints govern. Do not add the extra Go alternatives
`ipam_config` on zoned LB `PrivateNetwork` or `sqs_config` on
Functions/Containers v1beta1 `Trigger` and `CreateTrigger`.

`query_plan(entry, schema, row)` returns:

- `exclusive` and `mandatory` groups from `parameter.schema.x-one-of`
  and the parameter description. 19 operations have 14 optional and seven
  mandatory groups. The latter are Autoscaling `ListAlerts`, File
  `ListSnapshots`, Functions and Containers v1beta1 `ListTriggers`,
  `ListConsumptionLimits`, `ListOfferSubscriptions` and Mailbox `ListForwardings`.
- `repeated`: 163 string or string-enum lists. Repeat the same key per
  element, without brackets or indices. Omit an empty filter. Do not
  confuse an empty deletion selector with an instruction to delete all.
- `csv`: one scalar value on the wire. The SDKs join nine list inputs:
  Instance v1 `tags` on `ListIps`, `ListPlacementGroups`, `ListSecurityGroups`,
  `ListServers`, `ListPrivateNICs` and `ListVolumes`, plus `ListServers`
  `private_networks` and `servers`; Dedibox `ListOffers.sold_in`. Do not
  automatically split or repeat `ListImages.tags` or `ListSnapshots.tags`.
- `excluded_sdk`: Go-only relative to the schema, not usable parameters:
  zoned LB `ListIPs.attached` and `DeleteLb.migrate_flexip_to_ipam`.
  Three query operations have no generated Go route: `ListConsumptionLimits`,
  MNQ `GetProtocols` and Marketplace `ListFullImages`.

## Raw versus JSON

`file_modes(entry, schema, row)` returns a dictionary of exceptional modes.
Unlisted keys need normal declared-media handling. Do not select by endpoint
name, filename, certificate type, or a `content` property alone.

- Instance v1 `GetServerUserData` returns `{"200": "raw"}` despite the
  declared file response. `SetServerUserData` returns
  `{"request": "raw-text/plain"}`: send bytes with that content type;
  the documented response is 204. Both
  [handwritten Python](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway/scaleway/instance/v1/custom_api.py#L28)
  and [TypeScript](https://github.com/scaleway/scaleway-sdk-js/blob/bdcf7d6b598465431a728b81a165c58b21ffa861/packages_generated/instance/src/v1/api.utils.ts#L296)
  agree. Instance v2 user data and cloud-init instead carry base64
  `content` in JSON. No assumption of UTF-8 for opaque response bytes.
- For the other 20 file responses, `200` or the SDK projection's `2XX`
  maps to `json-file`: [name, content_type and base64 content](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-core/scaleway_core/bridge/scwfile.py)
  in a JSON object. The Python SDK reads JSON. The TypeScript SDK requests
  binary with an additional `dl=1`. That alternate option is **not**
  admitted here. This includes kubeconfig, Kubernetes user data, certificates,
  invoices, refunds, contracts, a DNS zone export and the footprint report.

Source provenance: official OpenAPI URLs are in each original entry;
[Go SDK](https://github.com/scaleway/scaleway-sdk-go/tree/5b23725addde5feee4fea5c961c1191f08f79402/api),
[Python](https://github.com/scaleway/scaleway-sdk-python/tree/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-async/scaleway_async)
and [TypeScript](https://github.com/scaleway/scaleway-sdk-js/tree/bdcf7d6b598465431a728b81a165c58b21ffa861/packages_generated)
are pinned. Handwritten bridge and utility files were inspected in the
matching hash-verified SDK tarballs, not added to the generated archive.
The offline tests bind the existing generated declarations and serializers;
they do not require those original tarballs or fetch anything. Source changes
require reviewing the original evidence, SDK matches, `REVIEWED` digests
and complete inventory diff, not automatically accepting new holes.
