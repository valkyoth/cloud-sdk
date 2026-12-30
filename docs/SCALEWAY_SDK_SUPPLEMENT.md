# Scaleway Go SDK control-plane supplement

**2026-12-30, source evidence only.** Against the C1 documentation build
`v1.9523.0`, the [pinned Go SDK](https://github.com/scaleway/scaleway-sdk-go/tree/5b23725addde5feee4fea5c961c1191f08f79402)
adds 18 public experimental Artifact Registry requests. This is not a
runtime implementation, a change to the catalog, an eligibility decision
for a customer, or a release waiver.

## Replay

Use the December C1 source lock and fetch policy for revision
`5b23725addde5feee4fea5c961c1191f08f79402`. Run C1 first: it verifies the
catalog and builds the offline YAML parser also used for historical
Reseller. The supplement uses Python's standard library and local Git,
not a Go toolchain. The following commands do not fetch anything:

```sh
python3 scripts/check_scaleway_inventory.py
python3 scripts/scaleway_sdk_surface.py
python3 scripts/test-scaleway-sdk-surface.py
python3 scripts/scaleway_sdk_surface.py --regenerate /tmp/scw-sdk-derived
cmp provider-drift/scaleway/sdk/routes.json /tmp/scw-sdk-derived/routes.json
cmp provider-drift/scaleway/sdk/artifact-registry.openapi.json /tmp/scw-sdk-derived/artifact-registry.openapi.json
```

`--control DIR` selects an alternate December C1 directory with
`inventory.json` and `sources/` for the supplement and tests. The default
supplement run checks every source and both derived files. `--sdk DIR`
selects a different bundle. `--regenerate NEW_DIR` requires the source
archives and lock but not the derived files. It writes **only** the two
projections, never in place. Treat partial outputs from any failed run
as invalid. Review the diff before integrating anything.

For an explicit **online** recapture of this same pinned SDK only:

```sh
python3 scripts/scaleway_sdk_surface.py --capture /tmp/scw-sdk-candidate
python3 scripts/scaleway_sdk_surface.py --sdk /tmp/scw-sdk-candidate
```

The target must not exist. Capture reuses C1's credential-free `Sources`
and URL policy, limits, HTTPS worker, deadlines and redirect rejection.
It requests the public Go SDK release listing and 65 exact GitHub raw
URLs. It reads the tree from C1 and the historical Reseller source from
the existing `--sdk` bundle, **not** from a retired endpoint. No cloud
resource, account configuration, live branch ref or executable SDK code
is needed. The releases listing is mutable; a missing v1.44.0 entry or
loss of public-alpha evidence is an error, not permission to reclassify
the API. A future revision needs a fresh tree, explicit parser, scope
and count review, and a separate C1 pin update.

## Evidence layout

Under [provider-drift/scaleway/sdk](../provider-drift/scaleway/sdk/):

- [sources.json](../provider-drift/scaleway/sdk/sources.json) records the
  C1 recursive tree, the historical record and the ordered release and
  Go source records (URL, SHA-256, byte length). `sources/<sha256>.gz`
  contains 67 archives of original bytes. The SDK sources are unmodified
  [Scaleway Go SDK](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/LICENSE)
  evidence under [Apache-2.0](../LICENSE-APACHE). The derived JSON files
  are local projections, not upstream documents.
- [routes.json](../provider-drift/scaleway/sdk/routes.json) lists each source
  file, receiver, operation, one-based `Path` line, method, template, scope
  and any catalog match. It retains C1's original SDK candidates, unmatched
  catalog rows, historical mappings, the supplemental entry and canonical
  control and schema digests. These digests cover sorted compact JSON without
  the final newline, not raw formatted files.
- [artifact-registry.openapi.json](../provider-drift/scaleway/sdk/artifact-registry.openapi.json)
  is the generated OpenAPI 3.1 projection. Verification rebuilds it from
  verified source bytes, not from its own schemas or the report.

The tree's SHA-256, revision and complete file set are checked before
walking `api/**/*_sdk.go` (including `api/std/std_sdk.go`). Each source is
also checked against its regular Git blob's size and object ID using
`git hash-object --no-filters --stdin`, without storing Git objects.
The generated Go subset is deliberately narrow: one request literal per
method, static strings and `fmt.Sprint(req.Field)` path terms. Unrecognized
expressions, unmatched requests, ambiguous normalized identities and
unaccounted fields fail replay. A `*_sdk.go` filename does not prove that
every method uses this generator. The route report counts `scw.ScalewayRequest`
literals, not handwritten HTTP calls.

## Route accounting

The comparison replaces placeholder names with `{}` on both sides.
Method, version, literal bytes and locality remain significant. A shape
match does not establish identical schemas, deployment or support.

| Generated route scope | Count | Treatment |
| --- | ---: | --- |
| `catalog-supported` | 1,439 | Already in C1. |
| `catalog-private` | 8 | Test service, not promoted. |
| `catalog-unresolved` | 2 | VPC next-hop and Web Hosting control-panel reads: unlisted in discovery, admitted as experimental at C30 and C61. |
| `deprecated-regional` | 53 | Legacy Load Balancer API only. |
| `public-experimental` | 18 | Artifact Registry contracts from this first projection (C28). |
| `unresolved` | 137 | The [second SDK review](SCALEWAY_SDK_EXPERIMENTAL.md) admits 122 as experimental and excludes 15. |

Of 1,657 generated requests, 1,449 match the 1,544 catalog operations.
The 95 catalog-only operations comprise 21 listed contracts and 74
`unlisted-only` rows retained for drift, not execution. The raw labels above
are not effective dispositions. The 137 routes in the second review comprise
Billing v2 (16), DataViz v1alpha1 (19), VPS v1 (12) and 90 in cataloged
families. The first three groups and 75 of the 90 were admitted.
See the [operation comparison](SCALEWAY_SCOPE_RESEARCH.md#beyond-family-matching).

- [Resource v1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/resource/v1/resource_sdk.go#L41)
  defines `ResourceType`, consumed by [Audit Trail](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/audit_trail/v1alpha1/audit_trail_sdk.go#L1784).
  It has no generated service. Standard models and Instance metadata also
  have zero **generated** requests. The latter contains five
  [handwritten guest operations](#guest-local-instance-metadata).
- [Regional LB](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/lb/v1/lb_sdk.go#L7128)
  is deprecated in favor of the [zoned API](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/changelog/may2023/2023-05-22-load-balancers-deprecated-regional-api-is-deprecated.mdx).
  The separate [zoned `TransferToIpam`](SCALEWAY_LB.md#c36-mutations)
  is experimental at C36. It is not the listed `MoveRegionalIpamIP`.
- [September Reseller v1](../provider-drift/scaleway/sdk/sources/a506856983c5b86e29353faececaa78fa0081e43b3f3b4f7cbd516d406abbf07.gz)
  explicitly names [Partner v1](https://www.scaleway.com/en/developers/api/partner-api/v1/schema.yml)
  as successor. Replay checks all seven organization method, path and ID
  mappings. `ListConsumptions` has no Partner alias; review Billing v2beta1
  separately. A successor does not imply field equivalence or shutdown.

## Guest-local Instance metadata

The [pinned Go file](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go)
contains a separate `MetadataAPI` using Go's HTTP client inside the running
Instance. [Archived bytes](../provider-drift/scaleway/sdk/sources/eb650268790c50f04dc80e0db7b24c6d35c3b9cdd5a53bb681b18932c2b16f18.gz):
14,633 uncompressed, SHA-256
`eb650268790c50f04dc80e0db7b24c6d35c3b9cdd5a53bb681b18932c2b16f18`.
These are **observed SDK contracts, not enabled cloud-sdk operations**.
They add nothing to the 1,657 generated requests or the 208 SDK-only
generated routes. See the [scope decision](SCALEWAY_SCOPE_RESEARCH.md#additional-http-surfaces).

| Go method (source line) | Guest-relative request | Go handling of HTTP 200 |
| --- | --- | --- |
| [`GetMetadataWithContext`](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L123) | `GET /conf?format=json` | Decode JSON into `Metadata`. |
| [`ListUserDataWithContext`](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L281) | `GET /user_data?format=json` | Decode `user_data` as an array of key names in a JSON object. |
| [`GetUserDataWithContext`](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L310) | `GET /user_data/{key}` | Return bytes, not a JSON envelope. |
| [`SetUserDataWithContext`](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L337) | `PATCH /user_data/{key}` with bytes | Discard the response body. |
| [`DeleteUserDataWithContext`](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L364) | `DELETE /user_data/{key}` | Discard the response body. |

The [common user-data helper](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L391)
sets `Content-Type: text/plain` and expects 200, including for writes.
The three keyed methods reject empty keys. A discarded reply is not proof
of an empty body or a 204. Neither the [internal address probe](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L90)
nor the [five deprecated wrappers](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_metadata_sdk.go#L446)
constitutes another user-facing operation.

The [offline supplement](../scripts/scaleway_supplement_evidence.py) checks
this exact Go layout and the two control schemas against the existing
source locks, Go comparison and coverage ledger. It does not execute Go,
resolve an address, retrieve documentation or call a service. Run after
the C1 YAML parser build:

```sh
python3 -B -W error scripts/scaleway_supplement_evidence.py
python3 -B -W error scripts/scaleway_supplement_evidence.py --json
python3 -B -W error scripts/test-scaleway-supplement-evidence.py
```

`--json` includes 108 field declarations local to this file: 99 in
`Metadata` (34 top-level and 65 nested in anonymous structs),
eight in `MetadataIP` and one in `UserData`. Named references are not
expanded per use; [`Image` is declared separately](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_sdk.go#L1377).
The inventory preserves the literal `publc` tag at line 216 and the
untagged `FileSystems` field at line 258. These are Go declarations,
not proof of actual server keys, nullability or requiredness. Re-review
the wire fields before proposing a provider binding.

## C3 and C28

The [visibility change](https://github.com/scaleway/scaleway-sdk-go/pull/3843)
and [v1.44.0 release](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.44.0)
identify a public alpha API. The [private beta program](https://www.scaleway.com/en/betas/#artifact-registry)
restricts access. Neither existing Container Registry v1 nor OCI distribution
contracts are aliases. `scaleway_scope.reviewed` verifies the Go and client
evidence and supplies the C3 generator with an experimental schema outside
the catalog loop. The raw comparison labels above are discovery results,
not a decision on customer SDK eligibility. See
[December decisions](SCALEWAY_SOURCE_INVENTORY.md#december-scope-decision).
The source URL is the pinned Go file, not a YAML URL. Do not send it to
C1's schema loader or append it to the accepted inventory. The 18 keys
are `artifactregistry/v1alpha1/Api/<operationId>`, owner 28, disposition
`supported` in the C3 **source denominator**, with experimental stability.
The field graph has 428 reachable declarations across the 18 contracts.
For execution requirements see [registry control](SCALEWAY_IMAGES.md).
The projection itself supplies neither execution evidence nor approval.

### Wire contract

The [generated API](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/artifactregistry/v1alpha1/artifactregistry_sdk.go#L925)
uses `https://api.scaleway.com/artifact-registry/v1alpha1/regions/{region}`,
the [standard token header](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/internal/auth/token.go#L12)
and advertises only [it-mil](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/scw/locality.go#L99).
All path fields are nonempty. The table gives paths relative to that base.

| Path | Methods | Additional input |
| --- | --- | --- |
| `/registries` | GET, POST | List by exactly one project or organization; create with name and project ID. |
| `/registries/{registry_id}` | GET, PATCH, DELETE | PATCH description and/or default KMS key. |
| `/namespaces` | GET, POST | List by registry ID; create with name and registry ID. |
| `/namespaces/{namespace_id}` | GET, PATCH, DELETE | PATCH description and/or KMS key. |
| `/repositories` | GET | List by namespace ID. |
| `/repositories/{repository_id}` | GET, DELETE | No body. |
| `/artifacts` | GET, DELETE | List by repository ID; delete by repeated `artifact_ids`. |
| `/artifacts/{artifact_id}` | GET | No body. |
| `/artifacts/{artifact_id}/tags` | POST, DELETE | POST a JSON name; delete by repeated `names`. |

- All lists have signed `page`, unsigned `page_size` (both 32-bit) and
  `order_by` defaulting to `created_at_asc`. The first three accept
  `name`; artifacts instead have `tags_filter` defaulting to `all`.
  Enforce `x-exactly-one-query` for ListRegistries; OpenAPI required
  flags on separate parameters cannot express that relation.
- [Query encoding](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/parameter/query.go#L14)
  omits nil pointers and repeats slice keys (`style: form`, `explode: true`).
  Requiring a nonempty DELETE selection is a **client guard**, marked
  `x-requirement-source`. Go itself serializes zero slice elements as no
  keys. Do not infer server validation, maximum sizes or safe retries.
- [JSON encoding](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/scw/request.go#L41)
  applies only to the five `SetBody` calls. Non-omitted request fields
  are required on the wire. Optional description and KMS ID pointers
  distinguish absence from an explicit empty string, not an instruction
  to send JSON null. `x-go-config-defaults` describes Go client behavior,
  not a request to read local configuration. Resolve explicit values
  before sending. Go checks path emptiness, not all server constraints.
- The projection covers 116 tagged fields across 26 structs and checks
  nine enum value sets and empty-string defaults. `x-go-type`,
  `x-go-field` and `x-go-json` retain the original bindings. Response
  pointer timestamps and key IDs admit null. No response property is
  asserted mandatory solely from Go's ability to decode it. Preserve
  unknown future enum values. [Sizes in bytes](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/scw/custom_types.go#L175)
  and list totals require unsigned 64-bit precision.
- [SDK success handling](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/scw/errors.go#L84)
  establishes `2XX`, not specific success or per-operation error codes.
  `DeleteArtifacts` has no response target; that does not prove a 204.
  Other deletes decode a resource. Wait helpers are not extra HTTP
  operations. Shared client behavior above is reviewed at the same pin;
  the capture archives `api/**/*_sdk.go`, not the shared `scw/` runtime.
