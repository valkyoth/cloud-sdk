# Scaleway 1.2.0 qualification

This is the unpublished Scaleway candidate on `main`, not an independent review
report. All seven packages target `1.2.0`. The [release plan](../release-crates.toml)
is in candidate mode: **no package is selected for publication**.
See the [service index](SCALEWAY_SERVICES.md) for what applications can call.

## Scope and evidence

The [plan](scaleway-commit-plan.md) began at `v1.1.0`. The independently
reviewed first checkpoint ended at `545cfae3`. Merge `7f95c470` integrated
the maintenance line through `f2947425`, including the published `v1.1.4`.
The dependency, package and SemVer baseline is `v1.1.4`. The independent
review must include the provider from the beginning, shared changes and
merge resolutions. Compare the full candidate with the published baseline,
not just its first-parent commits. The earlier review does not certify the
combined branch. Record the exact reviewed hash only after acceptance.

The 1,460 listed operations and 142 experimental extensions account for
1,602 contracts: 1,591 control operations and 11 Generative API operations.
The [protocol review](SCALEWAY_COVERAGE.md) adds 157 other data-plane
contracts and three streaming variants. The 11 Generative operations count
only once, giving 1,591 control and 171 data-plane contracts in total.

| Evidence | What it establishes |
| --- | --- |
| [Source inventory](SCALEWAY_SOURCE_INVENTORY.md) and [scope research](SCALEWAY_SCOPE_RESEARCH.md) | 1,460 listed operations plus 142 separately approved experimental customer contracts. The 74 unlisted-only operations have no binding. |
| [Coverage ledger](SCALEWAY_COVERAGE.md) and [protocol decisions](SCALEWAY_PROTOCOL_INVENTORY.md) | 1,591 control operations plus 171 data-plane contracts. Each is exercised in blocking, Send-async and local-async mode with offline fixtures. These are not 1,762 different network paths. |
| [Field audit](SCALEWAY_PROJECTIONS.md#locked-baseline) | The measured table reconciles wire positions, generated models and field declarations. Includes narrower accepted forms and recursive cases, not a claim that every value is accepted. |
| [Live record](SCALEWAY_LIVE.md) | 28 of 32 distinct read-only catalog routes matched at least once across builds. File Storage returned a server error; the three Data Lab catalogs rejected an unfamiliar partition. Subsequent Data Lab changes have offline evidence only. |
| [Fuzz qualification](SCALEWAY_FUZZ.md) | 16 Scaleway targets, 175 named seeds, bounded campaigns in a 55-target workspace. Smoke coverage does not prove arbitrary input safety. |
| [Platform matrix](PLATFORM_SUPPORT.md) and [package review](SCALEWAY_DEPENDENCIES.md) | Default dependency allowlist, portable feature builds, isolated consumers, native adapter tests and four locked dependency graphs. Cross-compilation is not native execution. |

### Integration limits

- No live mutation, service activation, customer-resource inspection or data
  plane was authorized. The catalog budgets were consumed. Do not retry
  these reads or use the test key in a release check. The
  [operator handoff](SCALEWAY_LIVE.md#operator-handoff) records intentional
  retention for separate work, not revocation or permission to reuse it.
- On 2026-12-28 the maintainer approved the remote SDK scope. Remote
  Instance user data and IAM SCIM configuration and token management are
  included. The [in-VM metadata service](SCALEWAY_SCOPE_RESEARCH.md#instance-local-metadata-api)
  and [IdP-managed synchronization](SCALEWAY_SCOPE_RESEARCH.md#iam-scim-provisioning)
  are separate follow-ups, outside the `1.2.0` coverage claim.
- The [protocol guides](SCALEWAY_SERVICES.md) specify supported subsets.
  A compatible upstream client, an API version string or a product name does
  not imply permission to use unlisted operations, arbitrary hosts or an
  upstream protocol's full parameter set.

## Trust boundaries

The SDK requires an explicit endpoint family, account or project scope and
locality where applicable. Use the [credential policy](SCALEWAY_CREDENTIALS.md)
and [request risk decisions](SCALEWAY_RISKS.md) together. Review even
read-only calls that expose sensitive data or incur cost. Client-side cost
approval is not a provider spending cap. Time, clock continuity, operator
identity, transport framing, TLS trust and destination storage are caller
responsibilities. Do not log request bodies, returned tokens, presigned URLs
or signed headers. Provider-supplied links do not grant new authority.

Use bounded pages, polling and response storage. A failed transfer must
not expose uncommitted bytes. Implementations of the transactional sink
must honor abort and commit, including cancellation during either step.
Local secret cleanup on normal return, error and cancellation does not
cover external copies or process aborts. Reconcile possibly delivered
mutations with independent observations before considering any new attempt.
The [workflow guide](SCALEWAY_WORKFLOWS.md) describes the decision points.

## Reproduction

Run from a clean checkout with the full Git history, release tags, the
[pinned tools](toolchain-policy.md), all configured cross targets and the
[fuzz toolchain](SCALEWAY_FUZZ.md). Install `cargo-semver-checks 0.52.0`
on the release host and put its bin directory on `PATH`. It is not a build
dependency. The gate uses offline SemVer comparisons, so cache the dependencies
of both `v1.1.4` and the current lockfiles before a clean-machine run.

```sh
scripts/check_scaleway_candidate.sh
```

This composes source comparisons, local tests and regressions, platform and
compiler matrices, fuzz smoke, advisory and license checks, downstream
examples, documentation, package verification, SemVer checks and independent
two-clone archive and SBOM reproduction. It needs public network access for
upstream references, tooling and advisory data. No provider credentials or
billable requests are required. The script refuses a dirty checkout or a
different final commit. A successful exit qualifies local evidence only.

The [release runbook](RELEASE_RUNBOOK.md) covers promotion. The public gate
`scripts/release_1_2_gate.sh` requires readiness at entry and exit, repeats
the candidate checks and verifies live governance. It must not pass during
candidate preparation. In particular there is no placeholder pentest report.
The [package matrix](CRATE_VERSION_MATRIX.md) is a preview, not authorization.
After first upload, the publisher checks the archive against the index
and verifies the required owner before proceeding.

### Additional package checks

`scripts/check_packaged_feature_graphs.sh` now builds all seven archives,
checks their contents and runs their locked all-feature tests outside the
workspace. The temporary checkout resolves first-party dependencies from
the other unpacked archives. This checks test fixtures and examples, not just
whether each library builds. The separate reqwest deterministic-root feature
also has a compile check.

On 2026-12-28 at `baafbf6f`, we extracted the `cloud-sdk-scaleway` archive
outside the workspace and used offline Cargo patches for its four unpublished
first-party dependencies. This tests the packaged files, not installation
from a public index.

- Rust 1.92.0 and 1.101.0 each passed 1,650 tests including doctests with
  all features. Only the four operator-only live profiles were ignored.
  The optimized workspace build passed 1,432 provider unit tests.
- On 1.101.0, package tests and all-target Clippy with warnings denied passed
  without default features, with each of the 19 features alone and with seven
  combinations: `control` or `generative` paired with either Rustls adapter,
  `registry,ingestion,s3`, `s3,serde` and `queues,topics`.
- The [portable feature set](PLATFORM_SUPPORT.md#feature-evidence) also
  compiled on 19 additional targets including 32-bit RISC-V, 32-bit Android,
  big-endian PowerPC and s390x. Two bare-metal builds had
  [dependency diagnostics](PLATFORM_SUPPORT.md#additional-targets). No
  extra target was run natively or added to the supported CI matrix.

## Checkpoint index

Commit IDs below locate implementation and follow-up work on the branch,
not review approvals. Cross-cutting fixes may affect earlier rows. Use
the [commit plan](scaleway-commit-plan.md) for the goal, deliverables and
verification at each checkpoint. The final row is this document and gate;
the reviewed commit belongs in the independent report, not a self-reference.

| Checkpoint | Scope | Implementation commits |
| ---: | --- | --- |
| 1 | Public Control-Plane Inventory | `6a2d5a9f`, `545cfae3` |
| 2 | Public Data-Plane Inventory | `4e1eca16` |
| 3 | Field-Level Coverage Ledger | `bbf95c25` |
| 4 | Drift And Source Refresh | `5a54650a`, `5f1ea714`, `7e7598b0` |
| 5 | Provider Crate And Feature Layout | `500a5f1d` |
| 6 | Authorities And Resource Identity | `67c5999f`, `5f1ea714`, `7e7598b0` |
| 7 | Credentials And Secret Lifecycle | `99a52646` |
| 8 | X-Auth-Token Transport Integration | `dc8609b3` |
| 9 | Signature V4 And Signed Requests | `6f3caf1d` |
| 10 | Data-Plane Authentication And Transfers | `4feaf5c0`, `795ad730` |
| 11 | Wire Formats And Bounded Decoding | `6ef94f55` |
| 12 | Pagination And Rate Policy | `2ebcafd5` |
| 13 | Operation Risk And Resource Workflows | `ebe85d4e`, `d599e954`, `d33c6ee1` |
| 14 | Projects, Contracts And Annotations | `cc37abf0`, `174e5305`, `9914f0d1`, `4a31d8c7`, `16106a53`, `f9daef8b`, `58e386a2` |
| 15 | IAM Identities And SSH Keys | `b20c557c` |
| 16 | IAM Policies, Credentials And Federation | `13ace9da` |
| 17 | Billing, FinOps And Commercial Catalogs | `06a33bd4` |
| 18 | Instance Inventory And Reads | `edb49a36` |
| 19 | Instance Mutations And Lifecycle | `f96cb204`, `b75ffc37`, `937d1595` |
| 20 | Instance Alternate Versions And Autoscaling | `e5978ee1` |
| 21 | Block Storage | `5ffe080a` |
| 22 | File Storage | `56434d29` |
| 23 | Object Storage Endpoints And Control | `f427aec3` |
| 24 | S3 Buckets And Configuration | `acddadcf` |
| 25 | S3 Objects And Versions | `26391b17` |
| 26 | S3 Multipart And Transfer Integrity | `b185d0c3` |
| 27 | S3 Access, Retention And Advanced Settings | `2f0e2eec`, `cc0cf6cb` |
| 28 | Container And Artifact Registry Control Planes | `da4f78c1` |
| 29 | Registry Distribution HTTP API | `af2a61dd`, `1701d4d6` |
| 30 | VPC And IPAM Reads | `a8250143` |
| 31 | VPC And IPAM Mutations | `9c12a728` |
| 32 | Public Gateways v2 | `d722bfaa` |
| 33 | InterLink And Site-to-Site VPN | `72082859` |
| 34 | Edge Services | `ba0aa7a3`, `efc7c735` |
| 35 | Load Balancer Reads | `2b7a462d` |
| 36 | Load Balancer Mutations | `fa911fda` |
| 37 | Elastic Metal Core | `7ac7ead3` |
| 38 | Elastic Metal Networking And Flexible IPs | `7b104ee5` |
| 39 | Dedibox And VPS Reads | `9d7afe4f` |
| 40 | Dedibox And VPS Mutations | `ec37a7a0` |
| 41 | Apple Silicon | `f59e2cb6` |
| 42 | Kubernetes | `f3daca48` |
| 43 | Serverless Functions | `1ae45444`, `a63824f1` |
| 44 | Serverless Containers | `54f08963` |
| 45 | Serverless Jobs | `d49ac9d1` |
| 46 | Managed PostgreSQL/MySQL Reads | `765d4abc` |
| 47 | Managed PostgreSQL/MySQL Mutations | `4d3e9c0a` |
| 48 | Managed Redis | `a36b672a` |
| 49 | Managed MongoDB | `4250c084` |
| 50 | Serverless SQL Databases | `94082e9c` |
| 51 | OpenSearch Management | `eef87c0b` |
| 52 | Kafka And NATS Management | `b211e25e` |
| 53 | Data Warehouse And Data Lab | `67054d38` |
| 54 | Queues And Topics Control Plane | `f7307cc8` |
| 55 | SQS-Compatible Queue Operations | `85c5523d` |
| 56 | SNS-Compatible Topic Operations | `86f52673` |
| 57 | RabbitMQ Management | `f37b8e2f` |
| 58 | IoT Hub | `06be14d6` |
| 59 | DNS And Domain Registration | `af0f4aaf` |
| 60 | Web Hosting Core | `58d5a0cf` |
| 61 | Web Hosting Services | `0939bffb` |
| 62 | Transactional Email | `f81b22a7` |
| 63 | Mailbox | `837816e1` |
| 64 | Cockpit And DataViz Control Planes | `a32e0ff5` |
| 65 | Cockpit Query And Administrative HTTP APIs | `6aae7b09`, `de9dbcfb`, `cfec8457` |
| 66 | Cockpit Ingestion And Binary Transfers | `6546beed` |
| 67 | Audit Trail And Environmental Footprint | `f7ec3f2f` |
| 68 | Secret Manager And Key Manager Administration | `6bd4a4f6` |
| 69 | Secret Values And Remote Cryptographic Operations | `f75b0dc6` |
| 70 | Quantum As A Service | `d391062e` |
| 71 | Dedicated Inference And AI Control | `5ef851ce` |
| 72 | Generative JSON APIs | `5dcce4c5` |
| 73 | Generative Audio And Batch APIs | `74d70347` |
| 74 | Generative Streaming APIs | `b5b10b60`, `c1703f62` |
| 75 | Unified Client And Workflows | `ddd199a1`, `4aa7cc67` |
| 76 | Completeness And Freshness Audit | `d7b7bc24`, `c3830ffd`, `ebda92c5`, `eec8a322`, `f6bf39d5` |
| 77 | Live Evidence And Cleanup Qualification | `af760e20`, `57ac737f`, `3f8f0e11`, `50bcd5dc`, `c8deebd2`, `8d2ed8ad`, `ba509d84`, `4a409668`, `91a7be40`, `a30a377e`, `9da4128d`, `fea709e0` |
| 78 | Adversarial And Fuzz Qualification | `3c888227`, `14543868`, `76243e0a`, `1bad75d8`, `9d44f317`, `a89dda74`, `35c1e516`, `76bce500` |
| 79 | Compatibility, Packaging And Supply Chain | `bc6ff178`, `d1707d9d`, `ed9fea7a`, `fd6b6d70`, `dd201683` |
| 80 | Full Provider Review And Release Candidate | `c5caed56`, `0803bfdf`, `c137e6ac`, `9d78eedf`, `baafbf6f`, `d23ca978`, `07861fb1` and this review candidate |
