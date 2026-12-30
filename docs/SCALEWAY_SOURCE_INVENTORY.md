# Scaleway Source Inventory

Status: source review, not SDK release qualification. The maintainer's
2026-12-28 scope decision replaces the September follow-up allowance.
Include the public catalog and separately identified customer SDK operations;
label supplemental contracts experimental. Monitor unlisted-only operations,
but do not expose them. No claim is made that Scaleway supports direct access
to a private or undocumented endpoint.

## Captured Evidence

The 2026-12-30 public capture contains 95 sources (8,168,330 uncompressed
bytes), documentation build `v1.9523.0`, 92 catalog entries, 91 OpenAPI schemas,
and 1,544 operations. Of those, 1,460 are listed, 76 unlisted and eight
belong to the explicitly fake testing service. This includes all documented
versions and is not an implemented operation count. The separate Object
Storage link is covered by the [protocol inventory](SCALEWAY_PROTOCOL_INVENTORY.md).

### December 30 source refresh

The 13:51 UTC comparison with `v1.9516.0` changed four schemas. Audit Trail
adds the `account_folder` resource type and its empty `account_folder_info`
choice. Regional Cockpit exporter SRNs now omit the data-source parent.
Two unlisted Account surfaces changed: the organization warning reasons
include `compliance_concerns`, and `NotifyAccount` is deprecated. Both
remain excluded. The SDK comparison and 17 raw discrepancies were reviewed
again. No route, required input, effect, authorization or retry policy changed.

### December 29 source refresh

The 20:05 UTC comparison with `v1.9503.0` changed four public schemas.
No route, visibility, admission decision, required input or operation
classification changed. The 1,878 ledger rows still include 1,762 supported
contracts. No application credentials or cloud operations were involved.

| Interface | Contract change |
| --- | --- |
| [Instance v2alpha1](SCALEWAY_COMPUTE.md) | Optional `cdrom_option` on create/update and returned servers and templates. |
| [Zoned Load Balancer v1](SCALEWAY_LB.md) | Flexible IP allocation ID and SRN, IPAM IP SRN and private network SRN. |
| [Account v3](SCALEWAY_ACCOUNT.md) | Contract signatures now have their own global SRN pattern. |
| [Audit Trail v1alpha1](SCALEWAY_AUDIT.md) | `account_contract_signature` is a resource filter value. |

Compared the [Go SDK](https://github.com/scaleway/scaleway-sdk-go/compare/12bf62aead45535f1a6f537530fa84e81b78a2e5...5b23725addde5feee4fea5c961c1191f08f79402)
and [Python SDK](https://github.com/scaleway/scaleway-sdk-python/compare/39bcd4445c87f6c4d66e0f9f293434580f2269de...50a9355af28be8ff96c49e2db36ecbe334da2436)
against the prior pins. SDK-only models inherit the new server and IPAM
fields. The SDK route sets are unchanged. Rebuilt the source ledger and
remeasured all typed control operations using local fixtures.

In addition to the complete Go tree and Billing discrepancy, the
[Go supplement](SCALEWAY_SDK_SUPPLEMENT.md) compares 65 generated files
at `5b23725addde5feee4fea5c961c1191f08f79402`. The
[Python and JavaScript index](../provider-drift/scaleway/clients/index.json)
retains the selected generated sources and upstream licenses. These clients
may share a generator. Matching routes corroborate a binding, not a
direct HTTP support guarantee or another trusted origin for execution.

- [Source and operation inventory](../provider-drift/scaleway/inventory.json).
- Raw evidence is stored in `provider-drift/scaleway/sources/<sha256>.gz`.
- SHA-256 and byte counts apply to uncompressed original bytes, not a reformatted
  or partially parsed schema.
- The index, flat literal catalog, nested navigation routes and independent
  schema-input registry must agree. JavaScript is inspected, never executed.
- Documented versions are retained unless explicit supersession evidence exists.
  Deprecation flags are recorded separately and do not silently remove operations.
- `owner_candidates` identifies the planned product checkpoints. The
  [coverage ledger](SCALEWAY_COVERAGE.md) assigns exact field-level and execution
  ownership. Use the [service tables](SCALEWAY_SERVICES.md) and
  [projection audit](SCALEWAY_PROJECTIONS.md) for what the SDK implements.

## Commands

Offline evidence verification and regressions:

```sh
python3 scripts/check_scaleway_inventory.py
python3 scripts/test-scaleway-inventory.py
cargo test --locked --manifest-path tools/prepared-coverage-check/Cargo.toml --bin source-yaml-json
```

Exact live-source comparison (public documentation only):

```sh
python3 scripts/check_scaleway_inventory.py --fetch
```

Checkpoint completion gate:

```sh
python3 scripts/check_scaleway_inventory.py --qualify
```

The checkpoint command independently replays the SDK supplement, compares
customer SDK routes, and applies the exact reviewed source digest. The raw
snapshot retains all 17 discovery discrepancies (12 unlisted schemas
and five SDK packages). The [September allowance](SCALEWAY_SCOPE_RESEARCH.md#september-follow-ups)
covered 20 candidates on an older digest. A change to the review
inputs cannot inherit the prior decisions by matching product names.

```sh
python3 scripts/check_scaleway_inventory.py --release
python3 scripts/scaleway_clients.py --fetch
python3 scripts/check_scaleway_drift.py --release
```

The inventory command checks scope only. The full drift release gate also
requires live comparisons and complete execution links; a green scope
decision alone is **not** release approval. The separate SDK fetch checks
the branch tips of the [Python](https://github.com/scaleway/scaleway-sdk-python/tree/50a9355af28be8ff96c49e2db36ecbe334da2436)
and [JavaScript](https://github.com/scaleway/scaleway-sdk-js/tree/bdcf7d6b598465431a728b81a165c58b21ffa861)
clients. `scaleway_clients.py --capture NEW_DIR` downloads only the exact
pinned archives; approve new source digests and review route changes before
regenerating. No archive member is unpacked by its upstream path.

To stage a fresh snapshot, use `--capture --directory <new-directory>`.
Capture refuses an existing directory; it never overwrites accepted evidence.
A failed capture can leave partial raw sources but never a completed inventory
lock. Use another directory to retry, and review before replacing evidence.
The [drift command](SCALEWAY_CONTROL_DRIFT.md) compares semantics; `--fetch` here is exact
and may flag documentation changes unrelated to API behavior.

## Retrieval And Parsing Boundaries

Only reviewed HTTPS documentation, asset, pinned GitHub tree and pinned SDK
source paths are admitted. Redirects are rejected, proxies are disabled, and
retrieval sends no authorization or cookies. Each source is limited to 10 MiB;
the run allows at most 256 sources and 128 MiB in aggregate. Workers run
sequentially with a 60-second whole-fetch deadline and a 30-minute overall
retrieval budget. Timeout handling kills and reaps the worker, including during
stalled DNS, TLS or buffered reads. No fetched code is executed.

Index and catalog discovery each run in a killable subprocess with a 30-second
deadline. Registry scanning advances forward through bounded blocks (1 MiB per
block and 1,024 characters for the route terminator search), rejecting incomplete
or nested registry markers rather than repeatedly scanning the remaining bundle.

The already-admitted isolated Rust YAML parser rejects expansion, duplicate and
merge keys, explicit tags, excessive depth/events, multiple documents and
non-finite YAML values. Numeric scalars must use JSON number syntax; their original
lexemes are emitted without conversion through `i64` or `f64`. Python preserves
integers exactly and uses `Decimal` for decimal/exponent values. YAML-only numeric
spellings are rejected rather than rounded or silently turned into strings.
Parsing has a separate 30-second subprocess deadline. Schema
references must resolve inside the same document; no external references are
fetched. Every generated inventory is rebuilt and compared from raw sources.

Operation paths follow the runtime canonical origin-path policy with an
8,192-byte limit, extended only for `{parameter_name}` placeholders. Authority,
query/fragment delimiters, dot segments, doubled slashes, invalid template syntax,
non-ASCII literals and non-canonical percent encodings fail before admission.
This is source validation, not permission to execute an operation.

These files are public-source evidence, not runtime dependencies or credentials.
The capture uses no PyYAML dependency and changes no published crate graph.

## December Scope Decision

See the [source investigation](SCALEWAY_SCOPE_RESEARCH.md) for precise
per-family evidence, limits and discrepancies. In particular:

- Add the listed Search, Data Orchestrator and Generative consumption limits
  schemas. The unlisted VPC next-hop list and Web Hosting control-panel
  list are customer-tool-backed reads, exposed only as experimental.
- Keep the 74 unmatched operations in the remaining ten unlisted schemas
  visible for drift without a callable binding. This covers Account
  organization/user, ISO and authentication surfaces, IAM unauthenticated
  flows, VPC NIC-expanded views, RDB encryption key, domain suggestions and
  Web Hosting Dedibox migration. This does not classify them as private.
- The 1,657 Go routes include 208 outside the documentation catalog. Python
  matches all 208 by method and path. Exclude 53 deprecated regional load-balancer
  routes. Include the 18 Artifact Registry operations with product-access
  restrictions and 122 [experimental customer contracts](SCALEWAY_SDK_EXPERIMENTAL.md).
  The remaining 15 are recorded but excluded, including internal, installer,
  console and platform sign-in flows. Billing v2, DataViz v1alpha1 and VPS v1
  are separate SDK contracts. Resource v1 is a shared Audit Trail model.
- Python and JavaScript lack the next-hop list. Both now agree with
  OpenAPI and Go on `MoveRegionalIpamIP` at `/move-regional-ipam-ip`.
  The former JavaScript path is not a fallback. The experimental
  `TransferToIpam` is a separate operation.
- Reseller v1 explicitly names Partner as its successor. Billing consumption
  requires a separate contract and is not an alias.

## Credentials And Cost Policy

The maintainer has made local Scaleway credentials available, but Commit 1 does
not read them or make authenticated service calls. Credentials are never source
evidence. Public schema retrieval creates no billable cloud resources.

Later live work must agree on an isolated project, explicit resource/region and
spending limits, allowed operations, and cleanup verification before creating or
changing billable resources. Credential availability is not permission to spend.

## GitHub And Review

Historical Commit 1 verification on 2026-09-26:

- Full `scripts/checks.sh` (including packaging, feature checks, Clippy,
  doctests, and default/all-feature workspace tests).
- Offline inventory reconstruction and exact live comparison of all 94 sources.
- 27 Python regression tests, including actual fetch/discovery worker timeout
  termination, 100,000 unterminated registry markers, exact numeric preservation
  across the complete parser bridge, and canonical operation-path admission.
- Four Rust parser test groups on the development toolchain and Rust 1.92.0.
- Isolated tool Clippy with warnings denied and formatting checks.
- SBOM freshness/completeness, documentation links, workflow governance,
  release-plan regressions, whitespace, and 500-line code-file policy.
- Checkpoint qualification with the exact approved follow-ups; final release
  qualification was confirmed to reject the unresolved entries.

No published manifest or lockfile changed. The isolated tooling SBOM now includes
the additional parser binary. This verification is not a pentest result.

The initial Commit 1 pentest reported registry-scan complexity, numeric rounding,
and unsafe path admission. The remediations above preserve the accepted inventory
and its follow-up digest unchanged. The maintainer confirmed the retest
and GitHub results at `545cfae3`.

CodeQL Default Setup was verified through GitHub's API as configured for Rust,
Python and Actions. No advanced workflow is introduced. GitHub documents that
default setup scans pushes to default/protected branches and pull requests
targeting those branches. See [GitHub setup types](https://docs.github.com/en/code-security/concepts/code-scanning/setup-types).

Keep Default Setup coverage for `main` and pull requests targeting it.
Verify an actual successful CodeQL run on the checkpoint's final revision; merely
having the configuration enabled or Rust CI green is not sufficient.

Commit 1 began after `v1.1.0`, including the intervening planning changes
and branch setup at `49ee09d7284b187d4b1d4b032de20765a6b3e524`. The current
[combined candidate](SCALEWAY_QUALIFICATION.md) uses the subsequent published
`v1.1.4` baseline. Independent review is pending.
