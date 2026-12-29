# Scaleway control body presence

Review date: 2026-12-29. Basis: [control inventory](../provider-drift/scaleway/inventory.json),
documentation build `v1.9516.0` observed at 20:05 UTC, plus the admitted experimental
schemas. This is a conservative input contract for this SDK. It does not claim that
the service rejects every other payload. No service requests were made.

## Generator hook

Use [scaleway_required.py](../scripts/scaleway_required.py) and the explicit
[decision table](../scripts/scaleway_required_review.py). The hook neither runs the
SDK replay nor reads a second ledger at generation time.

```python
from scaleway_control_wire import body_groups
from scaleway_required import body, required_fields
from scaleway_supplement_types import enriched

# For a supported control document only, not OpenaiApi.
schema = enriched(entry, original)  # once per document
for row in entry["operations"]:
    op = schema["paths"][row["path"]][row["method"].lower()]
    root = body(schema, op)
    extra = required_fields(entry, schema, row, op)
    if root:
        # With the control generator's Types and per-request Model:
        types.properties(model, schema, root, build=True, extra=extra)
```

- A fresh `set[str]` contains **additions only**, keyed by the exact C3 ledger ID.
  The original and [enriched](SCALEWAY_SUPPLEMENT_TYPES.md) documents are both
  accepted; take `op` from the same document. No write-back or recursive propagation.
- `Types.properties` already unions `extra` with the declared names and uses
  `body_groups(root)`. For a different consumer, use
  `set(root.get("required", ())) | extra` and apply groups separately. Do not
  pass `extra` into nested models. Top-level `x-python-required` on the current
  experimental schemas adds nothing beyond their existing `required` lists.
- Use this override for **presence**, not non-empty validation, numeric minima,
  truthiness or a request to synthesize defaults. `false` and `0` can be intentional.
  Preserve nullability and nested constraints independently. Do not copy requirements
  into shared schemas, responses, parameters, one-of arms or file bodies.
- `body` resolves the JSON root, or returns `{}` for non-JSON and absent bodies.
  Use `file_modes` for raw transfers and `query_plan` for parameters. A required
  request envelope is not a requirement to supply all of its properties.
- Unadmitted entries, a mismatched operation, changed source facts or a forged
  projection fail closed. Keep `original` for C3 and the [risk review](SCALEWAY_RISKS.md).
  The supplement does not modify the source ledger, risk decisions or approvals.

## Accounting

| Supported control scope | Rows | Nonempty JSON bodies | Top-level fields | Declared | Added |
| --- | ---: | ---: | ---: | ---: | ---: |
| Standard, excluding 11 OpenaiApi rows | 1,449 | 565 | 2,225 | 335 | 243 |
| Experimental | 142 | 51 | 113 | 70 | 0 |
| Total | 1,591 | 616 | 2,338 | 405 | 243 |

There are also 100 empty JSON schemas, 874 operations with no body and one raw
`SetServerUserData`. Of 154 affected operations, 139 previously had no unconditional
required fields. After union, 355 operations have 648 unconditional field occurrences.
That count excludes all 242 members of 87 exclusive and 21 mandatory groups.

## Reproduction

Run offline at repository root with the usual locked, cached C3 parser dependencies:

```sh
python3 -B -W error scripts/test-scaleway-required.py
python3 -B -W error scripts/scaleway_required_audit.py
python3 -B -W error scripts/scaleway_required_audit.py --show functions/v1beta1/Api/CreateFunction
python3 -B -W error scripts/scaleway_required_audit.py --json-lines
```

The [audit](../scripts/scaleway_required_audit.py) verifies the entire scope before
printing a row. `--json-lines` prints one record per ledger ID in sorted order,
including source URL, route, declared/additional sets, choice groups, excluded SDK
names, per-field reasons and available SDK evidence. `hold` means insufficient
evidence for unconditional presence; **it does not assert server optionality**.
No checked-in copy of that regenerated output is needed.

[Static replay](../scripts/scaleway_required_sdk.py) uses these official sources:

- [Go](https://github.com/scaleway/scaleway-sdk-go/tree/5b23725addde5feee4fea5c961c1191f08f79402)
  via [archived sources](../provider-drift/scaleway/sdk): exact method and route,
  `SetBody(req)`, JSON names, pointers, `omitempty`, union comments and assignments.
- [Python](https://github.com/scaleway/scaleway-sdk-python/tree/50a9355af28be8ff96c49e2db36ecbe334da2436)
  and [TypeScript](https://github.com/scaleway/scaleway-sdk-js/tree/9656ffc7c4dc9633a9fe9f5c4a768028a1201535)
  via the [pinned client index](../provider-drift/scaleway/clients/index.json).
  For `package` in the record, Python uses `scaleway-async/scaleway_async/<package>/`
  (`api.py`, `types.py`, `marshalling.py`). TS uses
  `packages_generated/<family>/src/<version>/api.gen.ts`.
- Python is bounded AST analysis only. Check keyword defaults, constructor
  forwarding, model fields where public, profile substitution, generated names,
  `if ... is not None` writes and grouped writes. Neither a required position
  in a client signature nor a Go value serialized at its zero value proves HTTP
  requiredness. Generated cURL samples are read as JSON data, never executed.
- Default replay checks TS routes and request model bindings. To repeat the
  additional TS **property** check on an existing local archive, run
  `python3 -B -W error scripts/scaleway_required_audit.py --typescript-archive /path/to/scwsdk-js.tar.gz`.
  Only the exact digest in [scaleway_clients.py](../scripts/scaleway_clients.py)
  is opened. Read generated request declarations in memory; no extraction to
  disk, imports or SDK execution. This archive is not required for generation.

612 nonempty JSON operations match the Go and Python SDKs: 2,318 schema fields
and 12 SDK-only fields. 611 also match TS; the archived TS types agree with the
Python required/optional split on the 2,317 matching schema fields. LB
`MoveRegionalIpamIP` uses `/move-regional-ipam-ip` rather than TS `/move-ipam`,
so that declaration is not counted. Four bodies lack a matching SDK request:
Generative APIs `SetConsumptionLimits`, Inference `VerifyModel` (already requires
`source`), IAM `CheckPermissions` and Instance `SetVolume`. The last two have
insufficient evidence for additional unconditional names.

## Decisions

The decision table is an exact list, not a heuristic for future services. The
339 Python-required body arguments missing from root `required` across 194
operations also occur in their generated cURL samples. Every one has a reviewed
verdict. 226 were retained:

- `operand` (196): clear resource identifiers, names, configuration operands
  and payloads, with matching public Go value fields, Python signatures and
  TS declarations, no choice/default and no conflicting guidance. Examples:
  `CreateSecretVersion.data`, the project deletion confirmation `project_name`,
  and the sole switch `UpdateServerCommitment.auto_renewal`.
- `stated` (24): corroborated by specific catalog text. Examples:
  `CreateAPIKey.description`, RDB `CreateUser.is_admin`, and the two LB PUT
  switches `UpdateFrontend.enable_http3` and `UpdateHealthCheck.check_send_proxy`.
  A PUT description alone is not a reason to require every possible property.
- `target` (6): Instance v1 attachment/detachment target `filesystem_id` or
  `volume_id` and snapshot export `bucket` and `key`. Go skips empty strings;
  the other clients require the operands and no substitute target exists.

17 further presence decisions follow the catalog despite an optional SDK
argument or absent route. Each link identifies the source schema in the lock.
Look in `info.description` for introductions and tables, otherwise in the
operation description.

| Source and operation | Additional exceptions | Evidence and conflict |
| --- | --- | --- |
| [Audit Trail](https://www.scaleway.com/en/developers/api/audit-trail/v1alpha1/schema.yml) `CreateExportJob` | `organization_id` | Request explicitly requires an organization, not just a name; SDK profile fills it. |
| [Functions](https://www.scaleway.com/en/developers/api/serverless-functions/v1beta1/schema.yml) `CreateFunction` | `name`, `runtime` | Creation table requires the non-nullable parameters. Clients generate a name; `unknown_runtime` is an enum placeholder, not a specified runtime. `namespace_id` is already a reviewed SDK candidate. |
| [Generative APIs](https://www.scaleway.com/en/developers/api/generative-apis-consumption-limits/v1/schema.yml) `SetConsumptionLimits` | `model_id`, `project_id`, `limits` | Update walkthrough explicitly names all three. No matched SDK method; generated example omits the list. |
| [Load Balancer](https://www.scaleway.com/en/developers/api/load-balancer/zoned/v1/schema.yml) `CreateAcl` | `match` | A match rule is necessary in addition to the name and action; the nested match criteria are alternatives. |
| [Mailbox](https://www.scaleway.com/en/developers/api/mailbox/v1alpha1/schema.yml) `CreateDomain` | `project_id` | Registration expressly requires the Project. The domain field in the model is `name`, not the prose spelling `domain_name`. |
| MongoDB [v1](https://www.scaleway.com/en/developers/api/managed-database-mongodb/v1/schema.yml) and [v1alpha1](https://www.scaleway.com/en/developers/api/managed-database-mongodb/v1alpha1/schema.yml) `CreateInstance` | `project_id`, `name` in each version | Both creation tables label these required. Profile and random name are client conveniences. The same tables allow empty, automatically generated endpoints. Nested volume rows do not establish unconditional root presence. |
| [RDB](https://www.scaleway.com/en/developers/api/managed-database-postgre-mysql/v1/schema.yml) `CreateDatabaseBackup` | `name`, `expires_at` | Operation specifically lists both. Clients generate a name and allow expiry omission. Expiry is still nullable. |
| RDB `SetPrivilege` | `permission` | Operation explicitly requires permission alongside the two names, even though the referenced enum has a `readonly` default. |
| [Transactional Email](https://www.scaleway.com/en/developers/api/transactional-email/v1alpha1/schema.yml) `CreateDomain` and `CreateEmail` | `project_id` on each | Both say to specify the Project. Region is a path parameter, not included. |

The only additions overriding **schema** defaults are the two individually
guarded enum cases above. Six profile and four generated-name exceptions refer
to SDK conveniences, not claimed server defaults. None generates a value.


## Withheld cases

The other 113 SDK candidates remain visible by ID in `CANDIDATES`. Some
reasons also occur on non-candidates in `PROSE`. These are review boundaries,
not suggestions to send empty values.

| Candidate verdict | Count | Examples and rationale |
| --- | ---: | --- |
| `flag` | 36 | Provisioning switches, publication, protection, aliasing and opt-ins. A client making the caller choose a boolean does not make the field compulsory. Contract `validated` is not inferred, nor are consent or domain contact publication flags. |
| `example` | 27 | The service walkthrough omits the argument or uses a different spelling. Includes Apple Silicon flags, data warehouse version and sizing, Web Hosting contact email, LB type and MessageQ `node_count` versus example `node_amount`. An omission is conflicting evidence, not proof the example works. |
| `metadata` | 15 | Free-text descriptions, including IAM applications, policies, groups, job definitions and K8s clusters. The API key distinction is intentional. |
| `internal` | 11 | Private Instance v1 replacement helpers for `SetSecurityGroup`, `SetSecurityGroupRule` and `SetSnapshot`. Signatures and writes are visible; private Python types are outside the archive. Do not require mirrored response fields. |
| `default` | 7 | Apple Silicon minimum bandwidth, private Block snapshots, DNS zone creation policy, Key Manager flags, and the Jobs v1alpha1 image's default command. |
| `optional` | 4 | RDB `volume_size` depends on volume type. Redis `tls_enabled`, Registry `is_public` and email `html` are explicitly optional. |
| `legacy` | 4 | Deprecated File `size` conflicts with the new source arms; RDB `is_ha_cluster` is deprecated. Instance rule `editable` is ignored and `enable_default_security` in the replacement is read only. |
| `conditional` | 3 | Cookie name only for cookie-based LB affinity, and Web Hosting `domain` has a free-subdomain alternative. |
| `ambiguous` | 6 | Account signature filter `contract_name`, Instance rule `position` and image `from_server`, K8s cluster `type`, Serverless SQL `version` and email `text` lack enough unconditional evidence. |

Further conflicts to preserve during integration:

- [Containers v1beta1](https://www.scaleway.com/en/developers/api/serverless-containers/v1beta1/schema.yml)
  calls all unmarked parameters required, but the creation example omits
  `privacy`, `protocol`, `secret_environment_variables` and `http_option`.
  Defaults or SDK optionality conflict; require only `namespace_id` and `name`.
- `body_groups` stays independent. The snapshot uses optional singleton arms
  for Audit Trail `s3` and Block v1/v1alpha1 `perf_iops` despite stronger prose.
  The singleton `cron_config` for Jobs v1alpha2 `CreateTrigger` is mandatory.
  Do not silently convert optional alternatives into unconditional fields.
- Edge Services describes mandatory alternatives for a backend, purge target,
  route and head-stage change. TLS `secrets` versus `managed_certificate` is
  also prose-only. The cache and DNS customization instructions do not imply
  unconditional `fallback_ttl` or `fqdns`. WAF `mode` has a placeholder default
  and customization wording, unlike the independently corroborated level.
  `CreatePipeline` mentions `dns_stage_id`, which is not an input.
- Jobs secret-update `path` versus `env_var_name` and File Storage's source
  alternatives have stronger prose than the exclusive group. Conditional
  Windows bootstrap fields, inference EULA acceptance, registrar legal form
  and TLD-specific extensions stay conditional. Never synthesize consent.
- No blanket admission of maps or lists. An empty set can mean removal, a
  default or no change. Records such as `DeleteHostingDomains.domains`,
  `BatchCreateMailboxes.mailboxes`, `SetPoolLabels.labels` and recipient
  lists need separate validation of presence versus cardinality. A sender
  and recipients do not imply that every address list must be present.
- The 12 SDK-only fields are excluded on **these** routes only: Functions and
  Containers v1beta1 create/update trigger `sqs_config`; Edge Services create/update
  DNS stage `full_private`; Jobs v1alpha2 create/update definition `private_network_id`;
  Instance v1 `CreatePrivateNIC.ip_ids`; LB `AttachPrivateNetwork`
  `dhcp_config`, `ipam_config` and `static_config`. Other spellings or versions
  are not admitted by analogy. MNQ deactivation prose mentions an absent
  `force_delete`. Serverless SQL mentions an absent `organization_id`.
- Of the **405 existing** requirements, 303 match mandatory Python arguments,
  59 use profile defaults, 28 have generated names, one has no matched SDK
  (`VerifyModel.source`), and 14 others permit omission in Python. Standard:
  DNS `UpdateDNSZone.new_dns_zone`, impact
  report `date`, LB `check_delay` and `check_timeout`, QaaS `platform_id` and
  `application_id`. Experimental: Edge Services `vpc_endpoint_ids`, DataViz
  deployment `tags` and `endpoints`, both server ID lists on Dedibox
  `AddRpnGroupMembers` and `CreateRpnGroup`, and Dedibox `CreateRpnV2Group.type`.
  This supplement cannot remove existing requirements. Verify Dedibox list
  semantics separately; omission is not necessarily equivalent to `[]`.
- Exactly five required fields admit JSON `null`: DNS `new_dns_zone`, impact
  report `date`, both QaaS process IDs, and the added RDB backup `expires_at`.
  QaaS describes creating a process for an application on a platform; the
  clients alone do not establish alternatives. DNS describes changing the
  name and/or ownership, yet requires both `new_dns_zone` and `project_id`.
  Keep the distinction between an omitted key and an explicitly null value.

## Review on change

The 98 document bindings cover admitted identities, methods, paths, request
schemas, relevant enum facts, descriptions, introductions and code samples.
Exact original and enriched forms are pinned separately where they differ.
The replay also checks SDK identities and the full field-level record digest.
A new field, signature change, changed fallback or renamed route needs manual
review. Reconcile the original and enriched body, all applicable clients and
prose, then update the decisions, bindings, counts and tests together. Never
refresh a digest solely to accept a changed candidate set.
