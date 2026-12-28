# Scaleway C77: optional catalog reads

**Status: partial live coverage, with discrepancies recorded below.**
No entitlement, account state or price was checked. This is a local, ignored
integration test, not a library feature or permission to run it. CI must
never be given a key. If any prerequisite below is uncertain, skip the
read and record **not run**.

## Evidence from 2026-12-28

The maintainer approved exactly one no-cost `ListNodes` read with an
isolated read-only application key. This approval has been consumed.
The source and contract pins below were checked before the request.

| Item | Result |
| --- | --- |
| Reviewed revision | `af760e20d3a982d8415d81116eca7d8119f918f3` |
| Staged executable SHA-256 | `e354b6217b7970a05d20375d63213d721a074301e828cc20ba3a8056194d598d` |
| Exercise | `control,blocking-rustls` on Linux; 1 passed, 0 failed, 0 ignored |
| Result | Fixture shape matched. The response body and count were not retained. |
| Other requests | None. No redirects, retries, project reads, writes or billable operations. |
| Resource cleanup | Not applicable; no resources were provisioned or changed. |
| Cleanup | Staged executable removed. See the [operator handoff](#operator-handoff) for credential disposition. |

### Public catalog pass

The maintainer separately approved zero-spend product metadata reads with
the isolated application. At `3f8f0e11288b16e409c4288fa69b41a7e03c5897`
(executable SHA-256 `90d87dfe2798ed5be1cde5e88de29e842dc3f17ef55ec2ed76770c42b73dbb8d`)
the first 15 entries were attempted once each. The process correctly failed:

- Eight matched: Edge Services plans, public product catalog, Block v1
  volume types, RDB engines, Functions runtimes, gateway types and both
  Redis catalogs.
- Six HTTP successes were rejected during typed decoding: both Instance
  v1 catalogs, Kubernetes versions and cluster types, Load Balancer types
  and RDB node types. These did **not** qualify.
- File Storage returned a server error. The run stopped without a retry.
  The remaining 16 entries were not attempted by this binary. The staged
  executable was removed. No remote resource cleanup was needed.

The disjoint second group ran once at
`50bcd5dc53f9223880cc6ae22ae4e1278eea6edd`
(executable SHA-256 `82e507defa69ce804d7a5d8ab64e42795abb008c4307f980a603911610b6428a`).
All 16 were attempted. The process correctly failed:

- Seven matched: Data Warehouse presets and versions, Kafka node types
  and versions, InterLink PoPs, VPN gateway types and Instance v2 volume types.
- The two Apple Silicon listings failed scope checks. Seven other HTTP
  successes failed value checks: Serverless SQL versions, the three
  Data Lab catalogs, transactional email offers, Block v1alpha1 volume
  types and Instance v2 server types.
- The executable was removed. No resource was changed.

### Diagnostic and verification

The maintainer approved two additional passes over **only** the 15 typed
rejections. Neither pass retried File Storage. The contract, operation and
target table SHA-256 for the initial and diagnostic passes was
`ffb743ad89cadc7fe05adb41f95b78fd51748bfc03896167b073d18ed166f32c`.
Both passes used private instrumented builds with static classification
labels, not release binaries. No raw fields or response values were retained.

| Pass | Base revision | Staged executable SHA-256 | Result |
| --- | --- | --- | --- |
| Diagnostic | `c8deebd259493a8cc7ca16cf37551b7d2ffbcef7` | `dfd434616983602cda524b57eaa3d5a72c0c7bb344ee4c9cceb73f4bc0624a22` | 15 rejected, exit 101 |
| Verification | `91a7be407727edecee627eb284552e6f19c60e28` | `d5262818d4bc2da9b074f862bd601f417ed1111420c64648f63c78c6826fd283` | 12 matched, 3 rejected, exit 101 |

For verification, Load Balancer types and Apple OS used the provider's
default page size under a bounded complete-page check. The revised table
SHA-256 was `0cae77b4ecb56310386a764549d56479ae8d298d237a9da48e6e667b6626da2b`.
The verification build also tested a missing-partition hypothesis for
Data Lab. Instead, all three Data Lab lists contained an unfamiliar,
nonempty partition. The exact spelling was not retained. The subsequent
[inert metadata policy](SCALEWAY_ANALYTICS.md#data-lab) has **offline**
regression coverage only; compatibility with these responses remains
unconfirmed.

Across revisions, 28 distinct routes had a matching observation out of 32
(62 total GETs, including the separate Edge read). Neither combined group
qualified. File Storage and the three Data Lab catalogs have no live success.
All approved reads are exhausted. The staged executables were removed.
No resource was created or changed.

Evidence applies only to the listed revisions and operations. Async paths,
other products and later changes use offline fixtures. Approval details
stay outside Git.

### Operator handoff

On 2026-12-28 the operator confirmed intentional retention of the credential
for separate work. This closes the SDK's use of the credential. Revocation
and local deletion are **not** claimed. The handoff does not authorize
another read, change the normal cleanup procedure for future runs or
qualify the unsuccessful catalog checks.

## Single-read eligibility

For the first profile only [Edge Services ListNodes](https://www.scaleway.com/en/developers/api/edge-services/v1beta1/schema.yml)
is eligible. The [locked contract](../provider-drift/scaleway/contracts.jsonl)
is `edge_services/v1beta1/Api/ListNodes` (owner 34), digest
`c23824166bcedebd176e4754dbdd95c693a8225ffd1346c7412c1641b012b28a`.
The schema SHA-256 is
`19ba53db0eab4d575b7b825d683408593c69b892020d576696b579e2bbfab2c8`.
It is a supported global public-catalog read, not sensitive, no precondition,
no pagination, retry `Never`. This lists provider node IPs, not customer
pipelines. The pinned API is v1beta1. No SDK-only experimental route is used.

- Exactly one authorized request at most: `GET /edge-services/v1beta1/nodes`
  on `https://api.scaleway.com:443`. No parameters, body or project.
  [Edge](SCALEWAY_EDGE.md) requires `AccountScope::Unscoped`, not anonymous
  authentication. Only the secret line becomes the protected `X-Auth-Token`.
- Budget **zero** paid operations, **zero** provisioned resources. Nothing
  in this read asks for activation, an order, data transfer from a resource,
  or an admission step. The ledger's read classification is **not** a price
  guarantee or a check on the account's plan. The operator must independently
  confirm current terms, zero cost including network access, and authorization
  for exactly this listing. No inferred eligibility from a working API key.
- Use only a separately approved, isolated, short-lived, least-privileged
  read-only application key. Never a production, user-wide, administrative
  or write-capable key. This harness cannot inspect grants, prove key pairing
  or enforce a server-side spending quota. If the necessary access cannot be
  isolated or costs cannot be ruled out, do not run it.
- Excluded and unqualified: every other Edge operation, every other product
  and account, project or organization lookups, IAM, billing, secret reads,
  one-time URLs, message consumption, models, registry and object downloads,
  all data planes, provisioning, mutation and deletion. No resource needed.
  No polling, second page, availability check, discovery, retry, fallback,
  proxy, custom origin or redirects. Never connect to returned IPs.

### Anonymous access

The pinned [Marketplace v2](https://www.scaleway.com/en/developers/api/marketplace/v2/schema.yml)
and [Product Catalog v2alpha1](https://www.scaleway.com/en/developers/api/product-catalog/public-catalog/v2alpha1/schema.yml)
descriptions advertise unauthenticated access. Their operation security
declarations, ledger and [typed control bindings](SCALEWAY_COMMERCIAL.md)
still specify `X-Auth-Token`. The Edge operation itself requires that header.
No anonymous listing is admitted by this harness. Unlisted unauthenticated
account or IAM flows are not public inventory probes. Public object or
registry pulls and public workloads are external resource access, not
substitutes. Do not try a second endpoint or downgrade after an auth error.

## Separately approved public catalogs

The optional catalog profiles must have their **own** operator approval.
One invocation cannot start another. The checked-in [31 cases](../crates/cloud-sdk-scaleway/tests/scaleway_live/catalog/cases.tsv)
pin each operation, contract digest and complete request target. This table
is compiled into the test. It is not a list of URLs to pass to an HTTP tool.
CI separately checks the table hash, ledger identities, official origin,
public catalog effect, no required state, no sensitive read and no retries.
The [typed constructors](../crates/cloud-sdk-scaleway/tests/scaleway_live/catalog/routes.rs)
are checked against each target using a mock before the credential file opens.

- Use only on the approved isolated project, under the same zero-spend
  rule. [Permission sets](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
  do not prove an operation is free. Check [current pricing](https://www.scaleway.com/en/pricing/)
  before each run. These reads list public product metadata, not usage,
  account inventory, workload execution or data transfers from resources.
  No API with an unclear charge, ID, project or organization is eligible.
- Global or Paris only. No account scope, proprietary data, IAM lookups,
  search terms, dynamic targets, additional projects, pagination beyond
  the initial page, or product activation. A request using `page_size` or
  `per_page` asks for three entries. Never follow returned references.
  The first runs requested `page_size=3` for `ListLbTypes` and `ListOS`.
  Both returned a complete catalog exceeding that size. The revised table
  omits the optional size on these two routes only. It retains the strict
  100-item and byte ceilings and requires actual length to equal the total;
  the runner never changes a query on failure.
- Two disjoint groups: primary (rows 1-15) and extended (rows 16-31).
  An independently gated schema recheck covers **only** the 15 typed
  rejections (rows 3, 4, 6-8, 10, 16-21 and 28-30, one-based). It is
  never selected automatically. It excludes File Storage and every
  previously accepted response. Its membership is checked before key I/O.
  At least one second between serial HTTPS GETs, 180 seconds per group.
  The same per-request timeouts and byte caps apply.
  There is no fallback to another route version. A transport or HTTP
  failure, retry advice, approval failure or output failure stops the walk.
  A rejected typed success is reported as a fixed category, not an accepted
  response. The remaining distinct entries may run, but the test must fail.
  Output is limited to the static operation IDs and fixed status labels.
- No live coverage for any product, location, operation or page not listed
  in the evidence. In particular these profiles do not test IAM, secrets,
  customer resources, subscriptions, database contents, AI calls, native
  protocols, data planes or any mutations. No cloud cleanup is required.

## Offline verification

Run in a credential-free checkout with the reviewed toolchains and cached
locked dependencies. No external provider CLI, SDK, curl or network probe.

```sh
python3 scripts/test-scaleway-live.py
RUSTUP_TOOLCHAIN=1.92.0 python3 scripts/test-scaleway-live.py
```

The [guard](../scripts/test-scaleway-live.py) checks the source bytes,
unique exact ledger row, target and dependency boundary. It builds with
`--locked --offline --no-run`, lists ignored tests without executing them,
and runs only named fixtures with closed stdin, a CI marker and no home or
credential environment. It also runs the adapter's injected blocked-resolver
fixture. The live test is **never** invoked by this guard, even negatively.
Default test discovery skips it. CI must not use `--include-ignored`.

The tests use synthetic files in disposable private directories beside the
test binary, fake argument/environment vectors, a simulated stalled job,
and a counted in-memory transport. They exercise strict modes and ownership,
link substitution, malformed input, buffer clearing, exact request bytes,
wrong scope and destination, redirects, failures, throttling, malformed or
over-budget responses and count drift. They do not establish live DNS, TLS,
IAM, provider behavior, or anonymous access.

## Operator-only execution

1. **Before making a credential available**, review this revision, pinned
   evidence, test source and dependency graph. Run the offline guard. Build
   the same isolated test executable, not an all-features bundle:

   ```sh
   cargo test --offline --locked --no-run -p cloud-sdk-scaleway \
     --no-default-features --features control,blocking-rustls --test scaleway_live
   ```

   Prefer an administrator-verified, read-only installation outside the
   checkout. On a trusted local workstation the operator may instead stage
   that exact build in a fresh private directory under their `0700` runtime
   directory. Use a regular `0500` executable, then set the staging directory
   to `0500`. All ancestors must be trusted, not writable by other users, and
   free of symlinks. Check the installed SHA-256 against the reviewed binary
   and verify dynamic library resolution before use. Remove the staged copy
   afterwards. This alternative trusts **all** processes of the operator;
   modes alone do not defend against the owner. Never use on a shared login.
   The test does not attest its own executable. No building, Cargo, mutable
   checkout scripts or untrusted launchers in the credentialed execution.
2. Only after independent approval, use a dedicated non-root Unix login,
   matching real/effective UID and GID, a trusted platform TLS store and
   resolver, no debugger, tracing, core dumps or surrounding log capture.
   Use the login's actual private home, not a path override. Provision the
   already authorized private file by an approved secure mechanism; never
   paste values into a command, argument, shell history, log or environment.
3. In that isolated **local interactive terminal only**, the following
   illustrates the exact invocation for an administrator-installed binary.
   It is not a CI command. Never strip CI indicators to bypass policy.
   Do not run if the original environment includes CI, proxies, endpoint
   overrides, untrusted loader settings or credentials.

   ```sh
   /usr/bin/prlimit --core=0:0 -- /usr/bin/env -i HOME="$HOME" \
     CLOUD_SDK_SCALEWAY_LIVE=edge-nodes-once \
     CLOUD_SDK_SCALEWAY_ACK=isolated-read-only-zero-spend \
     /usr/local/libexec/scaleway-live --ignored --exact read_only_edge_nodes --test-threads=1
   ```

   The [test entry](../crates/cloud-sdk-scaleway/tests/scaleway_live/runner.rs)
   requires terminal stdin, stdout and stderr, those four arguments in
   order, and exactly those three environment names with the fixed opt-ins.
   Only with separate approval for every pinned catalog entry, replace
   `edge-nodes-once` with `public-catalogs-once` and `read_only_edge_nodes`
   with `catalog::read_public_catalogs` for the first group. For the second,
   use `extended-catalogs-once` and `catalog::read_extended_catalogs` instead.
   The separate recheck requires `recheck-schemas-once` and
   `catalog::recheck_public_schemas`, with explicit fresh authorization.
   Do not execute profiles together.
   No test filter expansion, ambient API configuration, token variable,
   proxy, logging flag, arbitrary credential filename or CI marker is accepted.
   These checks prevent accidents; a hostile same-user process can fake
   environment and terminal state. The clean launch context is a trust boundary.

### Credential file

Only the fixed file `$HOME/.scaleway`. No config directory, profile, stdin,
discovery or fallback. Absolute UTF-8 home with no empty, dot, dot-dot or
control components; ancestors must be root- or operator-owned and not group-
or world-writable. The operator must own the home (`0700` preferred, or
`0710` for group traversal only) and the file (regular, one link, `0400` or
`0600`). A group granted traversal can look up known names and metadata
but must not be able to list or replace entries or read the file. No
symlinks. The [Unix reader](../crates/cloud-sdk-scaleway/tests/scaleway_live/source.rs)
walks directories with no-follow descriptors and rechecks file identity,
mode, size and timestamps across the bounded read. Non-Unix refuses live use.
See the [rustix dev-only boundary](dependency-admission-rustix.md).

The conservative accepted profile is two ASCII lines, in order:

1. Access key: `SCW` then 17 uppercase letters or digits. Shape-checked
   only; never transmitted, interpreted as account authority or printed.
2. Secret key: canonical lowercase, non-nil, hyphenated UUID spelling.
   No labels, quotes, BOM, whitespace or extra lines. LF or CRLF, consistent
   throughout, with at most one optional final terminator. Maximum 60 bytes
   plus a one-byte overflow probe. Other formats are not attempted.

The reader guards its entire scratch area with `SecretBuffer` and moves
the second line into a protected allocation. The single-read client takes
ownership using `XAuthToken::from_protected`. The catalog pass reads the
file once and makes a separate protected copy for each service-bound
client. No raw key bytes leave the private reader. Input and response
scratch are cleared on normal and error returns. No guarantee covers copies
inside OS caches, swap, TLS, the provider, pre-existing exposure or abrupt
process termination. Never use a real file for the offline tests.

## Single-read limits and evidence

The typed [probe](../crates/cloud-sdk-scaleway/tests/scaleway_live/probe.rs)
checks the official destination, operation identity, risk and prepared wire
before `Decision::Read`. It authorizes once and uses `ControlClient::blocking`
with the bundled fixed-origin named-header adapter. Connect budget 3 s;
total transport budget 10 s including DNS, TLS and response. An independent
15 s process watchdog also covers credential I/O, setup and teardown after
opt-in. Hard timeout exits 124 without relying on destructors. There is no
replay after any timeout, 3xx, 401/403, 429, 5xx, adapter or decode failure.

Body scratch is 524,288 bytes, retained headers 8,192 bytes. The native
adapter also bounds upstream HTTP/1 heads (64 KiB, 100 fields) and the
control policy bounds errors (65,536 bytes). Success must be HTTP 200 JSON,
no retry advice, no pagination, exactly `nodes` and numeric `total_count`,
one to 4,096 IP-only rows with an exact total and matching retained header
count if present. Compare shape, not individual addresses or a hardcoded
inventory size. No body, address, count, request ID, key, path from the
environment or provider error is logged. Only static test labels and
outcomes are exposed by the harness; the Rust runner supplies its own summary.

For **each** independently approved run, keep the approval reference outside
the repository. Record only the reviewed revision, binary digest, pinned
contract digest, date, static outcome and cleanup status here. Record
`not run`, `rejected`, `failed`,
`timeout` or `fixture shape matched`. The last claim requires exit zero,
the approved test name and exactly one passed test, none ignored
or failed. The catalog pass additionally requires a `matched` line per
pinned entry in the approved group. A list, filter matching zero tests or skipped test is not
evidence. Only the exact blocking reads qualify. Keep no raw traffic.
Failure or interruption can mean delivery is unknown; stop and escalate
contract or access drift for offline review. Do not retry or broaden access.

No cloud resource is created, changed or deleted. Resource cleanup and
mutation reconciliation are **not applicable**, not tested. Remove the
private mount and have the operator revoke the dedicated key through the
separately approved lifecycle procedure on success, failure or interruption.
Record credential cleanup as `confirmed`, `pending` or `failed`; escalate
pending or failed cleanup and do not claim qualification until confirmed.
The harness performs no revocation or follow-up API call.
