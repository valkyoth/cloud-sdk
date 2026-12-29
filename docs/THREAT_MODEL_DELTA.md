# Threat Model Delta Digest

## v1.2.0

The [Scaleway review](SCALEWAY_QUALIFICATION.md) separates experimental,
sensitive and billable operations. Credentials and presigned URLs have distinct
destinations; user-controlled input and returned URLs do not authorize a new
target. Trusted transports, clocks, revoked keys, service cost and ambiguous
delivery remain explicit caller boundaries.

Preparing a Hetzner alias replacement with an empty list is rejected. Clearing
all aliases requires a distinct body under the same server mutation permit.
Crates.io version checksums do not independently authenticate the bytes or
publisher. The transport preserves observed status on body failures, which
does not make a partial response a successful operation. Blocking stream
sources must still return control; deadlines cannot preempt arbitrary caller
code.

## crates.io Commit 11

The static archive path cannot inherit API credentials or an arbitrary response
URL. Streaming adapters remain trusted network/framing/deadline implementations;
the SDK validates bound origin/user-agent, normalized head, actual byte limits
and checksum-hook result before transactional sink commit. Cancellation and
errors abort tentative output. Caller checksum implementations and expected
metadata need independent trust; no new cryptography is implemented. Statistics
and reverse dependency graphs are bounded inert data, not freshness proofs or
resolver instructions. Hetzner's new network-members operation remains pending
coverage rather than silently accepted into the live drift baseline.

This document consolidates release threat-model changes. Earlier complete snapshots remain available from their signed Git tags and repository history.

Add future release sections here instead of creating another version-named file. Current policies live in the focused documents linked from each release note and in the release roadmap.

## v0.62.0

**Status:** historical reviewed snapshot  
**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.62.0/docs/THREAT_MODEL_DELTA_0.62.0.md)

## v0.63.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Surface; Controls; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.63.0/docs/THREAT_MODEL_DELTA_0.63.0.md)

## v0.64.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Surface; Controls; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.64.0/docs/THREAT_MODEL_DELTA_0.64.0.md)

## v0.65.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Assets; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.65.0/docs/THREAT_MODEL_DELTA_0.65.0.md)

## v0.66.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Surface; Controls; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.66.0/docs/THREAT_MODEL_DELTA_0.66.0.md)

## v0.67.0

**Status:** release candidate; pentest and retest passed.  
**Topics:** New Surface; Controls; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.67.0/docs/THREAT_MODEL_DELTA_0.67.0.md)

## v0.68.0

**Status:** implementation complete; pentest required.  
**Topics:** Assurance Gap Closed; Controls; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.68.0/docs/THREAT_MODEL_DELTA_0.68.0.md)

## v0.69.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Credential Exfiltration Through Endpoint Confusion; # Cross-Service Operation Confusion; # Mutation Or Billing Bypass; # Buffer Residue And Capacity Confusion; # Unbounded Concurrency Or Hidden Runtime Policy; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.69.0/docs/THREAT_MODEL_DELTA_0.69.0.md)

## v0.70.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Classification Drift; # Mutation Or Billing Bypass; # Credential Destination Confusion; # Executor Or Policy Divergence; # Buffer Residue And Cancellation; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.70.0/docs/THREAT_MODEL_DELTA_0.70.0.md)

## v0.71.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Classification Drift; # Unauthorized DNS Mutation; # Credential Destination Confusion; # TSIG And Zonefile Exposure; # Cancellation Residue; # Misleading FIPS Claims; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.71.0/docs/THREAT_MODEL_DELTA_0.71.0.md)

## v0.72.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Classification Drift; # Unauthorized Key Or Certificate Mutation; # Private-Key Disclosure; # Other Sensitive Request Bodies; # Unsafe Rotation Ordering; # Credential Destination And Cancellation; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.72.0/docs/THREAT_MODEL_DELTA_0.72.0.md)

## v0.73.0

**Status:** release candidate; pentest passed with no findings.  
**Topics:** New Boundary; Threats And Controls; # Classification Drift; # Unauthorized Cost, Mutation, Or Destruction; # Password Disclosure; # Large Or Malformed Responses; # Credential Destination; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.73.0/docs/THREAT_MODEL_DELTA_0.73.0.md)

## v0.74.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Incomplete Or Reordered Inventory; # Deprecated Endpoint Revival; # Credential Lockout; # Untrusted Upstream Bytes; # Protocol Ambiguity; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.74.0/docs/THREAT_MODEL_DELTA_0.74.0.md)

## v0.75.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Ambiguous Form Encoding; # Partial Or Oversized Output; # Secret Tail Retention; # Capability Overstatement; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.75.0/docs/THREAT_MODEL_DELTA_0.75.0.md)

## v0.76.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Credential Cross-Use; # Repeated Rejected Credentials; # Secret Lifetime And Diagnostics; # Live Lockout Testing; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.76.0/docs/THREAT_MODEL_DELTA_0.76.0.md)

## v0.77.0

**Status:** implementation complete; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Authentication Retry And Lockout; # Malformed Or Hostile Provider Data; # Data Lifetime And Diagnostics; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.77.0/docs/THREAT_MODEL_DELTA_0.77.0.md)

## v0.78.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Credential Destination And Request Confusion; # Hostile Or Contradictory Responses; # Data Lifetime And Diagnostics; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.78.0/docs/THREAT_MODEL_DELTA_0.78.0.md)

## v0.79.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Wrong Target Or Unintended Destruction; # Hostile Or Contradictory Responses; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.79.0/docs/THREAT_MODEL_DELTA_0.79.0.md)

## v0.80.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Wrong Target Or Mutation; # Hostile Or Contradictory Responses; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.80.0/docs/THREAT_MODEL_DELTA_0.80.0.md)

## v0.81.0

**Status:** implementation stop; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Wrong Target Or Mutation; # Hostile Or Contradictory Responses; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.81.0/docs/THREAT_MODEL_DELTA_0.81.0.md)

## v0.82.0

**Status:** implementation stop; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Unauthorized Or Wrong Reset; # Hostile Or Contradictory Responses; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.82.0/docs/THREAT_MODEL_DELTA_0.82.0.md)

## v0.83.0

**Status:** implementation stop; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Wrong Or Widened Route; # Unauthorized Or Replayed Mutation; # Hostile Or Contradictory Responses; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.83.0/docs/THREAT_MODEL_DELTA_0.83.0.md)

## v0.84.0

**Status:** release review complete; pentest and final retest passed.  
**Topics:** New Boundary; Threats And Controls; # Wrong Server Or Unsupported Capability; # Stale Or Replayed Authorization; # Hostile Responses And Failure Widening; # Data Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.84.0/docs/THREAT_MODEL_DELTA_0.84.0.md)

## v0.85.0

**Status:** implementation stop; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Wrong Server Or Configuration; # Duplicate Or Ambiguous Mutation; # Hostile Provider Data; # Secret Lifetime; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.85.0/docs/THREAT_MODEL_DELTA_0.85.0.md)

## v0.86.0

**Status:** implementation stop; pentest required.  
**Topics:** New Boundary; Threats And Controls; # Wrong Address Or PTR; # Duplicate Or Ambiguous Mutation; # Hostile Provider Data; # Credential And Endpoint Scope; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.86.0/docs/THREAT_MODEL_DELTA_0.86.0.md)

## v0.87.0

**Status:** implementation stop; pentest required.  
**Topics:** New Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.87.0/docs/THREAT_MODEL_DELTA_0.87.0.md)

## v0.88.0

**Status:** implementation stop; pentest required.  
**Topics:** New Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.88.0/docs/THREAT_MODEL_DELTA_0.88.0.md)

## v0.89.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.89.0/docs/THREAT_MODEL_DELTA_0.89.0.md)

## v0.90.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.90.0/docs/THREAT_MODEL_DELTA_0.90.0.md)

## v0.91.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** New Assets; New Untrusted Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.91.0/docs/THREAT_MODEL_DELTA_0.91.0.md)

## v0.92.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** New Assets; New Untrusted Inputs; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.92.0/docs/THREAT_MODEL_DELTA_0.92.0.md)

## v0.93.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** New Assets And Threats; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.93.0/docs/THREAT_MODEL_DELTA_0.93.0.md)

## v0.94.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** New Assets And Threats; Controls; Residual Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.94.0/docs/THREAT_MODEL_DELTA_0.94.0.md)

## v0.95.0


Status: release candidate; pentest and final retest passed.

## New Assets And Threats

v0.95 introduces operator-held Robot username and password files, a staged
live-test executable, two installed launchers, a root-owned manifest, and one
authenticated read-only network request. New threats include credential
exposure to build tooling or CI, launcher or artifact substitution, mixed
Cloud/Robot credentials, same-file aliases, filesystem races, secret retention,
custom endpoint exfiltration, invalid-login lockout, accidental mutation or
ordering, response/resource disclosure, and hidden retries.

## Controls

- Cargo staging rejects all Cloud and Robot credential variables and requires
  a clean reviewed commit. Credentials are provisioned only after the build
  environment exits and the bundle is installed in root-owned non-writable
  paths.
- Manifest format 3 binds the executable, isolated runner, Cloud launcher,
  Robot launcher, and reviewed commit. The runner validates ownership, modes,
  link count, directory trust, and already-open descriptor hashes before
  descriptor execution.
- The Robot launcher has one fixed mode. The runner clears inherited state,
  rejects additional arguments, destructive opt-in, bearer tokens, incomplete
  or mixed credentials, and selects exactly `read_only_robot_server_smoke`.
- Credential files must be separate private regular files in owner-only parent
  directories. Unix opens are descriptor-based with no-follow semantics and
  require effective-user ownership, one link, and owner-only permissions;
  non-Unix live loading fails closed. Oversized or empty values are rejected,
  and both complete source allocations clear on every return.
- Basic authorization is scoped to Hetzner, Robot, and the exact official HTTPS
  endpoint. `RobotClient::official` verifies that destination again.
- The only live request is bodyless `GET /server`. A compiled exact-match
  transport test exercises the shared live execution function and rejects any
  method, target, body, header, endpoint, or dispatch-count change. Static
  source checks remain secondary tripwires for mutation, permits, orders,
  transactions, custom endpoints, and workflow execution. No invalid
  credential or automatic retry is intentionally sent.
- Request, response, header, authorization, and credential storage stays
  bounded and cleanup-owned. Output and errors remain static and payload-free.

## Residual Boundaries

The SDK cannot prove provider-side Robot permissions or credential validity.
Even a read-only executable may hold credentials capable of mutations in other
software. Operators must use the narrowest separate Webservice account
available, verify credentials before the one run without intentionally causing
failed logins, monitor Robot security state, and revoke or rotate both values
afterward.

Root ownership is a local operational trust anchor, not reproducible signed
binary provenance. Filesystem caches, shell input, OS and TLS copies, crash
tooling, swap, process abort, allocator exhaustion, remote logging, provider
availability, and account billing remain operational boundaries. Live success
is point-in-time evidence and does not replace source drift, mocks, fuzzing,
platform qualification, or the mutation safety tests.

## v0.96.0

New threats are query-field omission, wrong operation ownership, duplicate or
scalar-collapsed arrays, stale generated contracts, and prose/schema encoding
conflicts. `SourceLockedQuery` validates the complete borrowed snapshot before
atomic encoding, caps it at 128 arguments and the request-target limit, and
rejects unknown fields, wrong kinds, missing required fields, duplicates,
invalid enums, timestamps, steps, and pagination. Preparation independently
checks the operation ID and clears all request storage on mismatch.

The embedded contract is generated only from pinned rows. Lock refresh makes
its freshness gate fail until separately reviewed regeneration. Metrics comma
encoding is an explicit reviewed upstream-prose exception. Semantically broad
but percent-encoded source strings remain caller-controlled filters, never
credentials, headers, paths, bodies, or endpoint authority.

## v0.97.0

Server Metadata adds a link-local cleartext origin, unauthenticated local
instance data, strict text/YAML parsing, and adapter HTTP support. Threats are
SSRF through configurable destinations, credential leakage, proxy or redirect
escape, route substitution, oversized or contradictory metadata, parser
ambiguity, stale prose-only source coverage, and staged-byte retention after
cancellation.

The provider owns all seven paths and the exact `169.254.169.254:80` identity.
Execution verifies that identity before one attempt, accepts no credential or
custom endpoint, and uses a direct raw connector with no proxy or redirect
layer. Decoders enforce aggregate and item bounds, exact fields, canonical
numbers, IPv4, CIDRs, MAC addresses, and network relationships while borrowing
caller storage. Cancellation clears staged bytes. Dedicated source mutation,
executor parity, adversarial, and fuzz evidence covers the new boundary.

HTTP metadata has no confidentiality or server-authentication guarantee beyond
the host's link-local routing and platform isolation. A compromised guest,
network namespace, hypervisor, kernel, or provider control plane remains
outside SDK control. Callers must not treat metadata as a secret or an
independent trust root for high-impact authorization.

## v0.98.0

New qualification threats are feature unification hiding an independently
broken graph, cross-compilation being mistaken for native execution, an
unsupported target reaching target-incompatible dependencies before the SDK
diagnostic, unreviewed build scripts entering conditional graphs, and a stale
docs.rs or MSRV claim. Independent feature commands, native feature tests,
expected-failure target jobs, exact manifest/build-script inventories, package
verification, and expanded locked all-target MSRV jobs fail closed on drift.
The native-build gate also traverses effective normal Cargo edges for every
production feature and admitted target; inactive optional and development
edges cannot satisfy or falsely violate the production backend contract. Every
unsupported target exercises all three transport features independently.

Hosted runners prove compatibility, not immutable toolchain provenance,
platform hardening, availability, or accreditation. FIPS remains absent and no
platform qualification result creates a FIPS claim.

## v0.99.0

New release threats are workflow authority drift, an unlisted package reaching
the publisher, internal milestones accidentally publishing, mutable or moved
tags, signer/account compromise, single-owner loss, stale external protection
claims, non-reproducible archives, incomplete dependency evidence, and review
independence being overstated.

The closed package policy, bounded pre-DOM rejection of YAML anchors and aliases,
semantic checks for both workflow filename extensions, exact expression,
action, action-input, step, command, and environment allowlists, execution
modifier rejection, exact GitHub-hosted runner and runner-matrix validation, and
a machine-readable live GitHub/crates.io baseline fail closed on reviewed drift.
The live baseline requires zero direct repository self-hosted runners and zero
organization or enterprise runner groups visible to this repository. SHA-pinned
read-only workflow checks, exact signed-tag and state checks,
two-clean-clone archive and SBOM comparison, and recovery procedures provide
further evidence. Provenance reads package policy, committed SBOM, source-tree,
and lockfile data from the captured Git object and rejects concurrent
source-state changes. The publisher contains no Git push, owner-management,
GitHub release, or CI entry point.

Maintainer and organization-administrator branch bypass, absent tag protection,
one crates.io owner, disabled GitHub secret scanning, release-host credentials,
provider account recovery, platform compromise, and external service
availability remain operational limits. Maintainer pentest work is not an
organizationally independent assessment, and reproducible source artifacts do
not prove a reproducible or accredited operating environment.

## v0.100.0

New threats are credentialed mutation escaping CI, accidental billable
dispatch, implicit retry, and mock tests being misrepresented as live provider
qualification.

The automated gate rejects credential and destructive-opt-in variables and
runs only exact mock-provider paths across Cloud, DNS, Security, Console
Storage, Robot mutation, and Robot order reconciliation. Robot purchase
dispatch is forbidden. No repository release command reads mutation
credentials, opens a live mutation connection, or requires an operational
attestation.

Residual provider behavior, account scope, billing, cleanup, and
uncertain-delivery risks remain unqualified by this offline evidence. Live
mutation testing is deferred to a separately reviewed future boundary and is
not claimed by v0.100.0.

## v1.0.0

No runtime, dependency, feature, transport, credential, or provider-scope
threat changes from v0.100.0. Stable support increases compatibility and
maintenance obligations but grants no additional authority. Cost, endpoint,
secret-lifecycle, platform, live-mutation, and FIPS exclusions remain exact.

## v1.1.0 Candidate - crates.io Commit 6

Response admission now rejects Cargo error envelopes on success statuses,
contradictory/malformed envelopes, ambiguous media and duplicate JSON fields.
It uses the existing protected incremental decoder moved to neutral core; no
ordinary payload tree or new parser is introduced. Error details are discarded
and public error chains are payload-free. Resource decoder callbacks must
protect copies they retain.

Identifying user agents and shared rate admission reduce accidental policy
violations. Trusted blocking adapters must perform exactly one synchronous
exchange with the supplied identity and no hidden retries/redirects. Independent
processes, bypassing adapters and caller-provided clocks require external
coordination; no async-client or global-egress guarantee is claimed. The complete
boundary and required tests are in [the wire policy](CRATESIO_WIRE_POLICY.md).

### crates.io Commit 7

Checked identifiers and operation-specific query parameters prevent delimiter
injection, duplicate inputs and shadowed filters. Continuations bind the exact
official origin, path and unchanged non-pagination parameters; transfer uses
the existing cleanup-owning core link and its dispatch checks. Traversal caps
and the separate rate gate remain explicit caller/driver obligations. There is
no default allocation or new runtime dependency. See [the request policy](CRATESIO_REQUEST_POLICY.md)
for SDK profile limits, opaque seek state, bounded cycle behavior and tests.

## crates.io Commit 8

Seven anonymous discovery operations now execute through checked raw adapters.
Origin and stable identifying user-agent are compared at construction and
dispatch. Custom adapters remain trusted not to inject credentials or perform
additional exchanges. The neutral inspection trait does not weaken reserved
headers. A process-wide owned admission guard survives async suspension and
imposes a new quiet interval after cancellation; no mutex spans await.

Discovery uses the existing incremental parser and bounded protected staging.
Known public response strings are ordinary caller-owned data; retained
schema-open badges remain protected. Redacted diagnostics do not make caller
rendering/logging safe. Limits, timestamp profile, numbered traversal limits,
shared-egress coordination and allocator/process-abort exclusions are explicit
in the [discovery contract](CRATESIO_DISCOVERY_POLICY.md).

Hetzner changes are restricted to the reviewed live schema and changelog:
image deprecation, IP names, all health target branches, and omission of the
legacy deprecated field at six exact paths. Present legacy values still
validate. The refreshed source locks remain fail-closed and never auto-accept
new upstream data. No live mutation, credential use, publication or FIPS
admission occurs in this checkpoint.

## v1.1.0 Candidate - crates.io Commit 9

Catalog search/metadata reuse discovery's bounded protected JSON staging and
private checked execution runner. Exact origin/user-agent, status/media/error,
response limits, one-second gate and async cancellation cleanup remain shared.
Includes bind expansion presence and default-version identity. Returned meta
links preserve authority/path/filters; page and relevance limits cannot silently
claim completion. Crate links stay inert and unknown version fields remain in
protected bounded storage. Public known strings still require safe rendering.
Optional list tokens enter only an explicit blocking trusted-adapter callback
with exact target/origin scope and cleared scratch. No cookie or implicit
Bearer conversion, retry, crawler or new dependency is admitted. The adapter
remains trusted to enforce wire policy and apply raw Authorization correctly.
See [the catalog contract](CRATESIO_CATALOG_POLICY.md). Pentest and remediation
retest passed at `41fd2611`; GitHub passed on evidence checkpoint `38d493a1`.
Provider delay is capped at 24 hours without remote gate poisoning; oneOf
generation and allocation-error classification fail closed. The substantial
bounded pause remains an intentional availability boundary, not an open finding.

## crates.io Commit 10

The [version surface](CRATESIO_VERSION_POLICY.md) reuses checked JSON admission,
protected model storage and the single process gate. Explicit seek pagination
prevents upstream's unpaginated default. Response identity, duplicate IDs,
checksum syntax and field bounds are checked; requirements, targets, unknown
kinds, links and HTML locations are inert metadata. README redirects and HTML
are rejected, not followed or rendered. No new credential or dependency edge
is admitted. Controller/source refreshes and the shared schema-validator
refactoring are part of the incremental pentest scope; pentest is pending.
