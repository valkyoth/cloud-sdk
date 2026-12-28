# Scaleway Control And AI Effects

Reviewed against the local 2026-12-28 Scaleway sources. This is **operation
metadata**, not execution coverage, permission, a price quote or permission
to run a live test. The scope is the supported OpenAPI-shaped input to C3.
No cloud API, credentials, billing call or network retrieval is needed.

## Offline check

```sh
python3 -B -W error scripts/scaleway_risk.py
python3 -B -W error scripts/test-scaleway-risk.py
python3 -B scripts/scaleway_risk.py --show account/v3/ContractApi/ValidateContractSignature
python3 -B scripts/scaleway_risk.py --inspect-source instance/v1/Api/ServerAction
```

Run from the repository root with the usual offline C1 parser prerequisites.
Both scripts build `source-yaml-json` with Cargo `--locked --offline`. The
first command checks exact membership in both directions. `--show` performs
the same full check before printing one record. `--inspect-source` displays
a current source fingerprint, URL, summary, description and any projected
preconditions **without validating or proposing a decision**. It is for
reviewing changes, not for gating a build.

There are 1,602 operations: 1,460 standard and 142 explicitly experimental.
The latter comprise the two reviewed unlisted schemas, 18 Artifact Registry
operations and 122 [other SDK operations](SCALEWAY_SDK_EXPERIMENTAL.md).
The 74 unlisted-only and eight private rows have no decision. Neither do
the excluded SDK methods or the separately audited data planes. The three
C3 stream contracts are variants of `createAudioTranscription`,
`createChatCompletion` and `createResponse`, not extra source operations.

| Risk | Count | Workflow treatment |
| --- | ---: | --- |
| `Read` | 656 | GET/HEAD only. A protected read still requires explicit opt-in. |
| `Mutation` | 231 | Includes query-like commands using non-read verbs. |
| `Destructive` | 453 | Loss, overwrite, interruption, revocation or irreversible change. |
| `BillableRead` | 1 | Possible metered retrieval; require cost authority. |
| `BillableMutation` | 155 | Provision, order, store, process, transfer, execute or enable spending. |
| `BillableDestructive` | 106 | Both destructive and potentially chargeable or financially binding. |

## Generator boundary

```python
from scaleway_risk import effect

# entry, schema come from check_scaleway_coverage.schemas(control).
# row is an unmodified member of entry["operations"] for a supported entry.
op = schema["paths"][row["path"]][row["method"].lower()]
decision = effect(entry, schema, row, op)
```

Use the original inputs, before adding generated fields or changing names.
Pass the original operation's decision into the associated streaming
descriptor too. Do not construct keys by stripping suffixes from arbitrary
IDs. The return value is a fresh dictionary with exactly five fields:

- `risk` selects the exact [C13 workflow](SCALEWAY_WORKFLOWS.md) impact
  and possible-cost class. No string matching on operation names or HTTP
  method determines the decision. There is no default for unknown inputs.
- `sensitive_read` is independent of impact. For 872 rows require a separate
  deliberate opt-in **before** dispatch, including on writes with sensitive
  inputs or outputs. Examples include one-use values, grants, JWT metadata,
  credentials, signed URLs, environments, personal and billing records,
  workload payloads and logs. Even `UpdateDatabaseBackup` can return a
  bearer download URL in the backup representation. All SDK `x-sensitive`
  markers are covered.
  A negative flag does not make arbitrary names, tags, payloads, errors or
  headers safe to log. Apply the normal redaction and erasure policy always.
- `precondition` requires a fresh, resource-specific remote observation
  for 900 rows, including every destructive decision. Use the permit's
  `require_remote_check()` and `RemoteState::Satisfied` mechanism. Do not
  set that flag on ordinary `read()`. A sensitive opt-in is not that check.
  A negative flag does not waive IAM, scope, cost, product or preview checks.
- `retry` is always `Never`. Do not add a replay path for transport errors,
  redirects, rate limits, truncated streams or ambiguous write outcomes.
- `reason` is a closed classification, for example `replace-or-overwrite`,
  `binding-contract` or `credential-material`. The complete vocabulary is in
  [the checker](../scripts/scaleway_risk.py). No reason grants approval.

Use `verify()` once per offline run to check the full set, including stale
rows no individual generator would request. It returns fresh reviewed records
by ID. `effect()` caches the verified manifest per process and rechecks the
input for every call. `verify()` reloads it. Fail the build on any mismatch;
never substitute a less restrictive classification.

## Review evidence

The links identify the official schema URLs **as archived locally**, not
live pricing or a guarantee about a later service revision. Decisions use
the most consequential supported request shape, not just common payloads.

| Source and operation | Reason for the guard |
| --- | --- |
| [Account contract v3](https://www.scaleway.com/en/developers/api/account/contract/v3/schema.yml) `CreateContractSignature`, `ValidateContractSignature` | Signature creation and signing carry commitment risk. Even the check is POST and never a read. |
| [Inference v1](https://www.scaleway.com/en/developers/api/inference/v1/schema.yml) `CreateDeployment` | The request can accept a model EULA and provision capacity. |
| [Transactional Email](https://www.scaleway.com/en/developers/api/transactional-email/v1alpha1/schema.yml) `CreateDomain` | `accept_tos` remains in the schema, although deprecated. Do not silently accept terms. |
| [Dedibox v1](https://www.scaleway.com/en/developers/api/dedibox/v1/schema.yml) `GetService` | The wire method is PATCH. The response includes service details. |
| [Secret Manager](https://www.scaleway.com/en/developers/api/secret-manager/v1beta1/schema.yml) `AccessSecretVersion` and `AccessSecretVersionByPath` | Both GETs may expire a version after one access. `EphemeralPolicy.Action` permits deletion or disablement. Check metadata, not the secret itself, before access. Creation can also disable the previous version. |
| [IAM](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml), [Web Hosting](https://www.scaleway.com/en/developers/api/webhosting/hosting/v1/schema.yml), [Load Balancer](https://www.scaleway.com/en/developers/api/load-balancer/zoned/v1/schema.yml) | Protect session/JWT metadata, secret keys, one-time password fields, session URLs, email and webhook data, including nested subscribers. A field in a reusable schema need not be populated on every call. |
| [Instance v1](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml) `ServerAction` | A single route can start, back up, stop or terminate. Termination can delete local volumes. |
| [Autoscaling](https://www.scaleway.com/en/developers/api/autoscaling/v1alpha2/schema.yml) `RefreshGroup` and [Kubernetes](https://www.scaleway.com/en/developers/api/kubernetes/v1/schema.yml) `UpgradePool` | Replaces instances or drains and replaces pool nodes. |
| [Audit Trail](https://www.scaleway.com/en/developers/api/audit-trail/v1alpha1/schema.yml) `UpdateTrail` | Omitting `cockpit` or passing null disables forwarding; changing destination can also change ingestion. |
| [Functions](https://www.scaleway.com/en/developers/api/serverless-functions/v1beta1/schema.yml) `UpdateFunction` | Redeploys by default. Capacity and memory affect cost. Upload and download URLs are separate sensitive reads. |
| [Domains and DNS](https://www.scaleway.com/en/developers/api/domains-and-dns/v2beta1/schema.yml) `UpdateDNSZoneRecords` | PATCH supports clearing all records as well as additions. |
| [VPC](https://www.scaleway.com/en/developers/api/vpc/v2/schema.yml) `EnableDHCP`, `EnableRouting` | Neither can simply be deactivated afterward. Enabling is not necessarily reversible. |
| [Managed database](https://www.scaleway.com/en/developers/api/managed-database-postgre-mysql/v1/schema.yml) `CreateInstanceFromSnapshot` | The service explicitly identifies a newly billed instance. Backup and log results can contain download URLs. |
| [Queues](https://www.scaleway.com/en/developers/api/messaging-and-queuing/sqs/v1beta1/schema.yml) `ActivateSqs`, `DeactivateSqs` | Activation explicitly does not start billing. Deactivation can force deletion. The same distinction applies to Topics. |
| [Generative APIs](https://www.scaleway.com/en/developers/api/generative-apis/v1/schema.yml) | Meter workload requests, including batches and audio, not the model catalog. Cancellation can leave processed results in storage. The separate consumption-limits operation can remove spend controls. |

## Matters for review

- `Billable` means **may incur or commit cost**. These sources do not
  provide a complete rate card. Verify prices, plan inclusions, eligibility
  and quotas per account and location. In particular,
  [Key Manager](https://www.scaleway.com/en/developers/api/key-manager/v1alpha1/schema.yml)
  `GetPublicKey` is guarded as a possible metered key request, not a claim
  that it always incurs a charge. Review per-call KMS/secret pricing, paid
  endpoint or link options, telemetry ingestion, storage and transfer,
  retained capacity, and early cancellation terms before enabling execution.
- A single static row may over-restrict a metadata-only PATCH, a free tier,
  cancellation, non-expiring secret, or acceptance of non-priced terms.
  C13 does not permit invented or zero prices to satisfy a cost guard.
  If pricing or authority cannot be confirmed, withhold execution. Separating
  payload variants later requires its own audited binding and tests.
- Signature creation versus final validation, the deprecated email terms
  flag and EULA-bearing deployments need product-specific confirmation of
  **who** may agree to **which version**. A workflow permit alone cannot
  establish that authority. No signature was requested or sent.
- Experimental SDK evidence does not establish support, entitlement, current
  billing or detailed failure semantics. Preserve the separate SDK review
  constraints, including product eligibility and irreversible transitions.
  For example, an SDK-only VPS power operation can combine restart and
  interruption risk. The source annotations do not authorize any live call.

## Updating evidence

Each file under `provider-drift/scaleway/risks/` contains sorted canonical
JSON objects, one per line. Its name gives the inclusive family range. A
record binds the five decision fields to `id`, `owner`, `experimental`,
`method`, `path` and `source_sha256`. The ID is the full C3
`family/version/interface/operation_id`. The SHA-256 covers selected source
identity and visibility metadata, top-level schema context (including SDK
provenance), shared path fields, the full inventory row, original operation,
the C3 reachable declaration graph and Secret Manager expiry definitions.
It uses C3 canonical encoding with exact schema numbers. This supplements
the source archives and their integrity checks, not a replacement for them.

1. Reconcile C1 inventory and C3 scope first. Read the operation description,
   actual path, all variants, nested request and response fields, applicable
   service documentation and experimental restrictions. Use `--inspect-source`
   for the proposed identity and `check_scaleway_coverage.py --show ID` for
   C3 declarations with the corresponding ledger in place.
2. Review impact, possible costs, protected material, prerequisites and retry
   independently. Add or change the exact record; preserve canonical encoding
   and global ID order. A deleted source requires an explicit deletion review.
   A renamed, newly admitted or changed operation never inherits a decision.
3. Review the diff, update the affected file's count and SHA-256 in `PINS`
   using `sha256sum`, then update targeted tests and reviewed counts. Rerun
   both offline commands. No command in the risk checker rewrites evidence,
   ledger, inventory, governance or approvals.
