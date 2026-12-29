# Scaleway typed control projection audit

C76 checks the path from each locked, supported `api.scaleway.com` operation
to the generated Rust control declarations. It is an offline companion to
[the coverage ledger](SCALEWAY_COVERAGE.md), not a new source of eligibility.

## Run

Run from the repository root with the locked tooling dependencies cached.
All control owners through C71 must be active. Only the integration test
builds the provider. No credentials, live service, generated writes or new
dependencies are needed.

```sh
python3 scripts/check_scaleway_projections.py
python3 scripts/check_scaleway_projections.py --json
python3 scripts/check_scaleway_projections.py --show account/v3/ProjectApi/ListProjects
python3 scripts/check_scaleway_projections.py --restrictions
python3 scripts/check_scaleway_projections.py --null-decisions
python3 scripts/test-scaleway-projections.py
cargo test --locked --offline --manifest-path tools/prepared-coverage-check/Cargo.toml --bin scaleway-projections
cargo test --locked --offline -p cloud-sdk-scaleway --features control --test required_nullable
```

`--show` still checks the **whole** catalog before printing one operation's
JSON. It includes method, route, authority-bound source, request and reply
representations, final statuses, effects, pagination, choices and field facts.
Logical addresses distinguish request path, query, body and response status.
`source_address` identifies the original position in the operation graph.
A supplemental item uses its parent address and `supplied_item`; a recursive
reference points back to its earlier logical address. `--json` reports counts.
`--restrictions` lists narrower explicit-null support by operation and path.
`--null-decisions` (alias `--strict-null`) prints all six required-null
decisions and their evidence. All modes apply the same strict checks.

## What Must Match

1. Reopen the locked schema and reviewed SDK supplements using the repository
   source APIs. Compare identities with the ledger and active calls independently
   of the generator cutoff. Require the exact supported ID set, unique routes
   and Rust operation IDs, matching owners, source, authority, authorization,
   experimental status, method, path, locality, risk, paging and three modes.
   Private, unlisted-only and other authorities cannot supply coverage.
2. Walk every reachable source object, including optional and nested properties,
   list elements, dictionary values and choices. Require the local wire names,
   positions, public symbols, exact presence, independent nullability, scalar
   representations, reference targets, constraints and constructor direction.
   Only reviewed source-to-SDK transformations are permitted. Check the mapped
   shapes themselves as well as recovery of the original evidence.
3. Independently join these uses to the pre-enrichment `operation_graph`.
   Require exact set equality for parameter, property and collection-element
   addresses per operation. This catches omitted members even in a shared model.
   Check statuses, media, headers and body obligations separately. Additional
   status codes (including errors), media variants, header schemas or unsupported
   shapes require review, even if an emitter currently selects just one success.
4. Regenerate in memory and require exact files, including pattern tables.
   Independently express the checked facts as a witness, not via the catalog
   emitter's declaration, type or rule formatters. Parse both sides with the
   existing locked `syn` toolchain. Compare model and field data, constructor
   arguments, operations and public module paths. Comments, docs and optional
   catalog lookups cannot stand in for a missing binding. No generated Rust
   is executed. All models must be reachable from an operation.

## Locked Baseline

These are different denominators, **not** additive coverage percentages.
A contract graph expands each shared reference once per operation. A logical
walk counts each use, ending a cycle at its checked back edge. A generated
declaration is counted once per interface, even when reused by many calls.

| Measure | Count |
| --- | ---: |
| Supported control operations / source schemas / Rust interfaces | 1,591 / 98 / 90 |
| Experimental / deprecated / paginated operations | 142 / 46 / 326 |
| Original wire positions | 44,219 |
| Parameters / properties / collection element positions | 4,277 / 36,505 / 3,437 |
| Generated models / field declarations (including one raw input) | 3,615 / 13,846 |
| Logical member uses (excluding locality and raw bytes) | 47,147 |
| Typed path / query / JSON input / JSON output members | 1,147 / 1,942 / 4,254 / 39,804 |
| Region / zone substitutions via locality policy | 767 / 421 |
| Collection element uses / recursive back edges | 4,461 / 353 |
| Nullable member / nullable element uses | 10,236 / 22 |
| Exactly-one / at-most-one group uses | 135 / 715 |
| Repeated / CSV query fields | 163 / 9 |

Input envelopes: 874 absent, 716 required JSON and one mandatory byte
argument. Output contracts: 1,399 documented JSON (including the File
exception) and 192 empty. There are no additional declared error responses
or response header schemas in this denominator. Transport errors and retained
headers are handled by [checked execution](SCALEWAY_CONTROL_EXECUTION.md).

| Declared status | Calls | Generated final-success policy |
| --- | ---: | --- |
| 200 | 1,275 | 1,274 JSON and one raw, exactly 200 |
| 201 | 9 | JSON, exactly 201 |
| 204 | 167 | Empty, exactly 204 |
| 2XX | 140 | 115 JSON: 200 or 201; 25 empty: 200 or 204 |

The SDK wildcard is narrowed deliberately. HTTP 202 is pending, not proof of
completion. The table describes the policies selected by the emitted reply
tags; keep the execution matrix tests for actual media/status behavior.
Instance v1 `SetServerUserData` maps `*/*` binary to raw `text/plain`.
`GetServerUserData` replaces the documented File's `name`, `content_type`
and `content` positions with `with_user_data` bytes under `text/plain` or
`application/octet-stream`. Those three fields are not claimed as separate
accessors. Other JSON File replies remain object models.

Other reviewed local representations include:

- 287 map-placeholder uses, 162 supplied list-item uses, 33 nullable
  protobuf scalar-wrapper uses and five time-series pair uses. These count
  logical uses, not extra upstream properties. Open JSON is restricted to
  the reviewed map **values**. Byte tags and base64 wire rules are distinct.
- VPC gateway v2 `UpdateIP.gateway_id` supports the documented empty-string
  detach case. CSV and repeated query representations remain distinct. Empty
  query arrays are rejected rather than being silently encoded as absence.
  The two explicitly excluded SDK-only LB filters (`ListIPs.attached` and
  `DeleteLb.migrate_flexip_to_ipam`) are not treated as missing source fields
  or added as supported inputs.

## Required Nullable Inputs

A required member cannot be omitted. A nullable type is a separate fact,
not proof that the service accepts JSON null in every context. For example,
an enum still excludes values it does not list. `Record::with_null` assigns
a nullable JSON member once; it is not an override of a constructor argument.
`Item<T>` models a nullable collection element. The 40 nullable query uses
have no JSON null token and can be omitted.

The locked control schemas contain **six** required nullable input positions.
One has a public null constructor, one enum excludes null, and four have
reviewed concrete-value requirements. No input signature is widened.

| Operation | Input | Callable representation |
| --- | --- | --- |
| `vpc/v2/Api/SetAcl` | `rules[].description` | Text via `AclRuleInput::object` or explicit null via `AclRuleInput::without_description` |
| `baremetal/v1/Api/BatchCreateServers` | `common_configuration.zone` | `CreateServerRequest::object` with one of six zones matching the route |
| `environmental_footprint/v1alpha1/UserApi/DownloadImpactReport` | `date` | Concrete RFC 3339 report period start |
| `qaas/v1alpha1/Api/CreateProcess` | `platform_id` | Concrete reviewed platform ID |
| `qaas/v1alpha1/Api/CreateProcess` | `application_id` | Concrete reviewed application ID |
| `domain/v2beta1/Api/UpdateDNSZone` | `new_dns_zone` | Concrete DNS target name in the approved project |

- **VPC.** The [ACL schema](https://www.scaleway.com/en/developers/api/vpc/v2/schema.yml)
  requires the description key. The helper emits `"description":null`, not
  an omitted member or an empty string. The syntax check requires the actual
  public method on `AclRuleInput` and its assignment to `Self::DESCRIPTION`.
  [Public API tests](../crates/cloud-sdk-scaleway/tests/required_nullable.rs)
  check exact prepared bytes and reject reuse of the text approval for null
  and vice versa. The existing [traffic fixtures](../crates/cloud-sdk-scaleway/src/control/api/tests/vpc/traffic.rs)
  exercise the complete null exchange. This is not a null restriction.
- **Elastic Metal.** The [batch configuration schema](https://www.scaleway.com/en/developers/api/elastic-metal/v1/schema.yml)
  combines a nullable string type with the closed enum `fr-par-1`, `fr-par-2`,
  `nl-ams-1`, `nl-ams-2`, `pl-waw-2`, `pl-waw-3`. Null is not a member.
  A valid but different zone also fails the route check. The Go zone tag
  `-` is not a JSON null precedent for this nested configuration.
- **Environmental Footprint.** The [report instructions](https://www.scaleway.com/en/developers/api/environmental-footprint)
  require a report date and document the earliest period (2024-10-01).
  The typed request selects a concrete period and must match the independent
  review. The audit does not infer a default period from a nullable type.
- **QaaS.** The [operation description](https://www.scaleway.com/en/developers/api/qaas/v1alpha1/schema.yml)
  specifies both an application and a platform. Both keys are required and
  separately checked against a compatibility decision. Neither identity
  can be inferred from the other or replaced by a default.
- **DNS.** The [update schema](https://www.scaleway.com/en/developers/api/domains-and-dns/v2beta1/schema.yml)
  requires the target name and project. Its broad description does not
  document a null target or grant project-transfer authority. The client
  supports an explicit rename within the reviewed project. The
  [Project guide](https://www.scaleway.com/en/docs/organizations-and-projects/project/add-resources-project/)
  does not support moving resources between projects.

The audit reads the [pinned Go declarations](https://github.com/scaleway/scaleway-sdk-go/tree/5b23725addde5feee4fea5c961c1191f08f79402/api)
without executing them. `omitempty` on the report date, both process IDs
and the DNS name permits omission of an unset pointer, not evidence for an
explicit null. The four restrictions are SDK policy, not a claim that the
provider rejects every other spelling. Public documentation informs the
decisions; the offline check does not fetch it.

## Drift Checks

Default verification matches the exact operation, logical address, original
source address, operation graph digest, required membership, type, enum,
Rust input model and symbol, and Go declaration for each decision. New or
stale cases fail, including a same-count replacement. Review changed evidence
and update the decisions with a public API test, not a wildcard exemption.

At C71, 2,173 member uses are schema-required, 243 additionally required by
SDK review and 328 additionally required by product policy. Another 44,403
are individually optional, sometimes subject to choice groups. Of the extra
requirements, `rdb/v1/Api/CreateDatabaseBackup.expires_at` and 57 product
positions narrow explicit null. They are separate from the six above.
Two independent fingerprints in `scripts/check_scaleway_projections.py` pin
the sorted triples of operation, full position and decision origin: 571 local
presence decisions and 98 other null restrictions (40 queries, 57 product,
one SDK review). A new, removed or reclassified restriction requires reviewing
the actual positions against the prior catalog before repinning.

## Scope

This checks generated contracts, not every admissible value or execution
trace. It does not evaluate macro expansions, prove the behavior of hand-written
validators or transports, compare live deployments, or establish that a
service will accept every schema-valid value. Product validation, scope,
sensitivity, size and effect policies can be stricter. Run the existing
source, compatibility, execution, product and release checks separately.
This audit neither observes fresh official sources nor evaluates data planes.
See [the catalog checks](SCALEWAY_LIVE.md#diagnostic-and-verification)
for observed deployment differences. Response-only handling of null records,
empty references and unrecognized Data Lab partitions is restricted by
operation and field path; it does not change request types or SRN parsing.
