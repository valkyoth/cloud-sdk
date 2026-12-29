# crates.io Commit Plan

Status: completed with the [`1.1.0` release](RELEASE_PLAN.md). This plan
records the original 51 operations and each checkpoint's review requirements.
It does not authorize tagging or publication.

For current usage, see the [provider guide](../crates/cloud-sdk-cratesio/README.md),
[source lock](CRATESIO_SOURCE_LOCK.md) and
[unified client](CRATESIO_UNIFIED_CLIENT.md#measured-execution-coverage).
Invitation listing and update by invitation ID joined the original scope
in [`1.1.2`](../release-notes/RELEASE_NOTES_1.1.2.md), for 53 operations
and the same seven Cargo overlaps.

## Checkpoint History

Commits 1 through 9 were accepted; the user confirmed GitHub green on the Commit 9 evidence
checkpoint `38d493a17c6741691e676be16fa6ac341ed28642` and authorized Commit 10.
Version-detail pentest/retest passed at `94c004b2`; the user confirmed GitHub
green on evidence checkpoint `51a7d946` and authorized Commit 11.
Commit 11 passed its incremental pentest at `03301ac5`; the user confirmed
GitHub green on evidence checkpoint `5c925018` and authorized Commit 12.
Commit 12 passed its incremental pentest at `7d98a087`; the user confirmed
GitHub green on evidence checkpoint `7d4c147b` and authorized Commit 13.
Commit 13 passed incremental pentest and GitHub at `9a1f2020`.
Commit 14 passed incremental pentest and GitHub at `fae5b5a1`.
Commit 15 passed incremental pentest and GitHub at `42e534bd`.
Commit 16 passed incremental pentest and GitHub at `9fabe832`.
Commit 17 passed incremental pentest and GitHub at `04f24c38`.
Commit 18 passed incremental pentest and GitHub at `ddb12f74`.
Commit 19 passed incremental pentest and GitHub at `f49b7712`.
Commit 20 passed incremental pentest and GitHub at `df5892e7`.
Commit 21 passed incremental pentest/retest and GitHub at `cbcaf17f`.
Commit 22 full-service review and focused remediation retest passed at `96ae9a2c`.
Final release qualification, GitHub acceptance and maintainer publication
approval were separate from these checkpoints. See [Release Decision](#release-decision).

## Decision Summary

The train comprised **22 logical checkpoints** followed by one service release.
Remediation, documentation corrections and merges could add Git commits without
changing the numbered scope.

The target was every operation in the original public crates.io OpenAPI lock
and the [seven Cargo compatibility profiles](CRATESIO_UNIFIED_CLIENT.md#cargo-compatibility-profiles).
The SDK is a client, not a registry server or a replacement for Cargo.
It does not expose crates.io's private OpenAPI document,
browser-only session handling, undocumented routes, or bulk-data behavior that
contradicts the crates.io data-access policy.

Each checkpoint required passing local checks and an incremental pentest
against the preceding accepted commit before the next checkpoint could begin.
The final checkpoint additionally required a full-service pentest and retest
before version selection, tagging or publication.

## Commit Checkpoint Workflow

`Commit N` names a logical checkpoint, not one literal Git object or a
release. The original workflow on `main` required:

1. The approved `v1.0.0` release tag as the initial comparison baseline.
2. Normal commits for the numbered scope.
3. An incremental pentest of the complete diff from the accepted baseline
   through that checkpoint's `HEAD`.
4. Committed fixes and retesting of the complete range until green.
5. Recording the accepted commit hash without tagging or publishing.
6. Using that hash as the next checkpoint's comparison baseline.

Only the final qualified candidate was eligible for a release decision and,
if approved, a signed tag and crate publication.

## Preliminary Survey

This assessment was refreshed on 2026-08-31 against:

- the official [crates.io OpenAPI document](https://crates.io/api/openapi.json);
- the official
  [Cargo Registry Web API](https://doc.rust-lang.org/cargo/reference/registry-web-api.html);
- the data-access policy linked by the OpenAPI document; and
- official [`rust-lang/crates.io`](https://github.com/rust-lang/crates.io)
  commit `ea3b6ebad504d9701bc41f4d2f1d32ab864cee94` as
  secondary implementation evidence.

The observed OpenAPI 3.1 document exposed 40 paths and 51 public operations.
Seven operations overlapped the stable Cargo Registry Web API contract: publish,
yank, unyank, owner list/add/remove, and crate search. The remaining 44
operations were crates.io-specific and explicitly described as experimental and
subject to change. Cargo's `/me` login URL is an instruction target rather than
an API request and is not counted as an operation.

The OpenAPI document exposed three authentication schemes:

- a raw API token in the `Authorization` header;
- a bearer-format temporary trusted-publishing token; and
- a browser session cookie.

Every observed operation had a non-cookie route: anonymous, API token,
trusted-publishing token, OIDC body or one-time path token. The SDK could
therefore cover all 51 original operations without ingesting or replaying
browser session cookies.

The linked data-access policy requires clients to prefer the sparse index,
static crate downloads, RSS feeds, or database dumps when those sources fit the
task. Direct crates.io API use is limited to one request per second and requires
an identifying `User-Agent`. The deployed policy route used content negotiation:
requests without an HTML `Accept` header returned `404`, while
`Accept: text/html` returned the crates.io application. Commit 1 therefore bound
both the deployed route and the policy component in the official source
repository at the pinned commit.

The survey copies had these SHA-256 digests:

- OpenAPI JSON:
  `c9c1e39be547cca34ebde188cf3b52e66906ab23c50357ca51c766853139a17f`;
- rendered Cargo Registry Web API page:
  `2e349014e3bc95e7896f3e33ddbee2fdbb30de0a4ec58dca5dd8b1bd6f98a138`;
- deployed data-access route:
  `47cb6a1d933a908deba30caf6440b5b9cc135c220102dd15ffeccd44cdad25ab`;
- pinned OpenAPI source:
  `05319ccd6c1fa9e0e3ac9acd86fca932ccd1100358c5e395427b6322ce4d7810`;
- pinned data-access policy source:
  `db5078a31e412c395321b95124ba5e4b3db7954e1d2a66a9a5847c3cbbaca802`.

Commit 2 also observed the policy file on the official `main` branch.
At this checkpoint it had the same digest as the pinned policy source;
the separate identity exists so a future policy edit becomes semantic drift.

The maintained manifest, operation matrix, and Cargo compatibility matrix are
documented in [`CRATESIO_SOURCE_LOCK.md`](CRATESIO_SOURCE_LOCK.md).

## Scope Rules

1. The service maps to one provider crate: `cloud-sdk-cratesio`.
2. Provider-neutral transport, sanitization, testkit, polling, pagination, and
   execution controls remain in existing neutral crates.
3. Default provider features remain empty and `no_std` compatible.
4. No generated source file or hand-written code file may exceed 500 lines.
5. All 51 operations in the original lock receive request, response, error,
   authentication, retry, idempotency, and authority classifications.
6. Publish, owner changes, yanking, token revocation, and account changes never
   execute implicitly.
7. Publish is non-idempotent and is never retried automatically.
8. Official crates.io endpoints are the safe default. Custom endpoints are
   explicit and never receive credentials from untrusted configuration.
9. The official high-level client enforces the current API request-rate and
   identifying-user-agent policy.
10. Cookie authentication, private routes, and undocumented frontend behavior
    are excluded even when visible in the crates.io source repository.
11. Coverage is claimed only for rows in the committed operation matrix.
12. A numbered commit cannot widen scope assigned to a later commit.

## Commit 1 - Source Lock And Finite Scope

Checkpoint status: accepted after incremental pentest, remediation, retest, and
green GitHub checks.

Goal: establish the exact crates.io and Cargo protocol support claim before
service code exists.

Deliverables: bounded retrieval of the public OpenAPI document, Cargo Registry
Web API page, deployed data-access policy, and relevant official source
evidence; exact URL, redirect, size, digest, OpenAPI version, path, method,
operation ID, stability, auth, request, response, and policy records; and a
matrix assigning every discovered row to included, deferred, excluded, or
superseded.

Verification: independently reproduce source digests; reject cross-origin
redirects, malformed JSON or HTML, duplicate operation identities, unresolved
references, unknown auth schemes, missing policy text, and unclassified rows;
prove that all 51 public operations are represented; and rebuild observations
without rewriting accepted locks.

Exit criteria: the exact public operation count and seven stable Cargo overlaps
are reviewable, no row is unclassified, the deployed access policy is resolved,
and any change to the 22-commit estimate is made here before implementation.

Incremental pentest scope: Commit 1 source-lock and scope-classification boundary.

## Commit 2 - Drift, Policy, And Compatibility Detection

Checkpoint status: accepted at
`17650825a067b0748399ddfbf8cb9f066bd6b66d` after incremental pentest,
remediation, green retest, and complete local verification. This was the
comparison baseline for Commit 3.

Goal: turn upstream API, Cargo contract, and access-policy changes into
fail-closed maintenance events.

Deliverables: a crates.io adapter for the neutral provider-drift engine;
operation, parameter, schema, auth, content-type, status, and stability
fingerprints; Cargo contract fingerprints; policy fingerprints for rate,
user-agent, and preferred-data-source rules; and an explicit lock-refresh
workflow.

Verification: fixtures for additions, removals, renames, requiredness changes,
schema changes, auth changes, policy changes, stable-to-experimental conflicts,
redirects, timeouts, oversized documents, and unavailable policy pages; prove
that failed or incomplete observations never update accepted evidence.

Exit criteria: one command reports every classified drift category and cannot
silently accept a changed experimental operation or weakened access rule.

Incremental pentest scope: Commit 2 drift and policy-observation boundary.

## Commit 3 - Crate, Identity, And Module Boundaries

Checkpoint status: accepted at reviewed implementation commit
`5b05e70732f5ffc62949617b22829a613c55388c` after incremental pentest,
remediation, green retest, and complete local verification. The evidence commit
containing the permanent report became Commit 4's comparison baseline after
its GitHub checks passed.

Goal: add the service without coupling crates.io behavior to neutral core code.

Deliverables: `cloud-sdk-cratesio`; provider and service identities; empty
default features; feature ownership for models, Serde, and execution adapters;
bounded modules grouped by catalog, accounts, ownership, publishing, and
trusted publishing; README, package metadata, licensing, and docs.rs setup.

Verification: default and all-feature builds; `no_std` compile checks; external
provider-identity tests; forbidden dependency-graph checks; package-content
inspection; file-length policy; and proof that unrelated provider crates do not
depend on crates.io code.

Exit criteria: the new crate is independently consumable, contains no endpoint
implementation yet, and preserves all workspace platform and dependency
boundaries.

Incremental pentest scope: Commit 3 crate and feature topology.

## Commit 4 - Endpoint And Request-Target Safety

Checkpoint status: accepted at reviewed implementation commit
`b613b1a25b31a85a04b0d79b955364a8e2a65ee9` after incremental pentest,
remediation, green retest, and complete local verification. The evidence commit
containing the permanent report became Commit 5's comparison baseline after
its GitHub checks passed.

Goal: make official routing safe before credentials or operations exist.

Deliverables: constants and constructors for `https://crates.io`, staging, the
static download authority, and any source-locked trusted-publishing authority;
validated relative request targets; redirect policy; and visibly explicit
custom-endpoint constructors.

Verification: host, port, path, query, fragment, user-info, Unicode, control
byte, encoded separator, traversal, downgrade, redirect, and authority-confusion
tests; prove credentials cannot cross an authority boundary and download
source proofs and redirects can execute only through SDK-created empty-header
raw requests. Prove invalid generic API targets fail before transport dispatch,
and safe callers cannot pair a synthetic or unrelated response with a
separately verified transport to assert production provenance.

Exit criteria: official constructors cannot be redirected to an attacker host,
custom endpoints require an explicit unsafe-trust decision, and targets are
validated and bounded before transport execution. Production redirect proof is
causally bound to the exact executor that produced its committed source
response.

Incremental pentest scope: Commit 4 endpoint and redirect boundary.

## Commit 5 - Credentials And Authentication Contexts

Implementation status: incremental pentest and remediation retest passed.
Reviewed range: accepted Commit 4 evidence commit
`3c9b2ad6c230f069b75b1138cbbebecbe350aba7` through
`e79273b7f4d4bafa0520e0b7105dd11012b782af`. The permanent
[pentest report](../security/pentest/cratesio-commit-5.md) records the resolved
test-coverage finding. GitHub CI and CodeQL passed, including the code-identical
CI retrigger at `2f1c8582`, the Commit 6 comparison baseline. This checkpoint
did not authorize tagging or publication.

Implemented contract: [credential policy](CRATESIO_CREDENTIAL_POLICY.md).
Protected storage and adapter preparation are available under `alloc`, without
changing default features. Later checkpoints added authenticated execution,
remote token revocation and trusted-publishing exchange. The callback here
is an explicit trusted adapter API.

Goal: represent each non-cookie authentication mode without accidental leaks or
header confusion.

Deliverables: protected API-token, trusted-publishing-token, OIDC assertion,
email-confirmation token, and owner-invitation token types; raw API-token versus
Bearer formatting; scoped credential application; rotation and caller-buffer
sanitization paths; and redacted diagnostics.

Verification: whitespace, CRLF, control byte, empty, oversized, duplicate
header, wrong-scheme, wrong-authority, clone, drop, rotation, source-buffer
cleanup, and Debug/Display redaction tests; compile-fail tests prevent applying
trusted-publishing tokens to unrelated operations.

Exit criteria: credentials are context-bound, never stored in ordinary owned
strings by the SDK, never appear in request-target diagnostics, and cannot be
attached to static downloads or foreign hosts.

Incremental pentest scope: Commit 5 credential and authentication surface.

## Commit 6 - Wire, Error, Rate, And Response Foundations

Implementation status: incremental pentest and remediation retest passed.
Reviewed range: `2f1c858293dfa472e0aba753d129872e01f82fa1` through
`d2a7105002f129da7dcba5d8dc0d3661362d4290`. The permanent
[pentest report](../security/pentest/cratesio-commit-6.md) records the contact
validation finding and regression tests. GitHub CI and CodeQL passed at
`f079a65cec1fefb529371f2e8128beb4098f6e6f`, the Commit 7 comparison baseline.
This checkpoint did not authorize tagging or publication.

Implemented contract: [wire policy](CRATESIO_WIRE_POLICY.md). The existing
bounded incremental decoder is now provider-neutral under `cloud-sdk/alloc`,
with unchanged Hetzner compatibility exports. Response admission uses that
decoder without introducing another JSON parser or ordinary payload tree.
The synchronous process-wide gate is a trusted adapter boundary. Later
checkpoints integrated it into authenticated and async client execution.

Goal: define one checked wire contract for all crates.io operations.

Deliverables: JSON success and provider-error envelopes; detection of Cargo's
error envelope even on HTTP 200; bounded response sizes; content-type policy;
`Retry-After` parsing; one-request-per-second scheduling metadata; mandatory
identifying user-agent policy; and payload-free public errors implementing
`Display` and `core::error::Error`.

Verification: status/content-type matrices; malformed, duplicate, unknown, and
oversized JSON; 200-with-errors rejection; missing or invalid `Retry-After`;
429 and 503 classification; user-agent injection; concurrent rate-limit tests;
and redacted error-chain tests.

Exit criteria: callers cannot accidentally treat a crates.io error as success,
the official client cannot exceed the source-locked API rate, and diagnostics
contain no credentials or response payloads.

Incremental pentest scope: Commit 6 wire, error, rate, and diagnostics boundary.

## Commit 7 - Identifiers, Queries, And Pagination

Implementation status: GitHub green at `89910ad7`; user authorized advancing to Commit 8.
Original comparison baseline: `f079a65cec1fefb529371f2e8128beb4098f6e6f`.
The required review range included implementation and any remediation commits.
The [request policy](CRATESIO_REQUEST_POLICY.md) records source-owned versus SDK
limits, exact query coverage, continuation bindings, the SemVer oracle and tests.
Default builds remain allocation-free. Operation clients and resource-specific
JSON metadata decoders followed in later checkpoints.

Goal: make all path and query construction canonical, bounded, and policy aware.

Deliverables: crate name, semantic version, category slug, keyword, user/team
login, numeric ID, owner, include selector, sort, query, page, per-page, and
seek-link types; percent encoding; source-locked limits; and typed pagination
that handles both full meta links and legacy `more` responses.

Verification: boundary, Unicode, reserved byte, encoded separator, traversal,
duplicate parameter, ambiguous version, integer overflow, page-depth, unknown
include, malformed next/previous link, and property tests; cross-check SemVer
behavior against the admitted Cargo grammar.

Exit criteria: no operation performs ad hoc path/query interpolation, returned
pagination links are revalidated against the official authority, and access
policy limits remain enforceable across pages.

Incremental pentest scope: Commit 7 identifier, query, and pagination surface.

## Commit 8 - Taxonomy And Site Discovery

Implementation status: incremental pentest and remediation retest passed at
`2c0746982c927929f63a08ff034bd3d132f0a4d3`; the user confirmed GitHub green
on evidence checkpoint `71e3f972ee68995be7b0be048dc7a856c5f1a611`.
Comparison baseline: `89910ad7cab7a1549a67f16e7bea7556557c4f3e`.
The [permanent report](../security/pentest/cratesio-commit-8.md) records the
pagination consistency finding, remediation and verification. That evidence
commit is the Commit 9 incremental comparison baseline.
The [discovery contract](CRATESIO_DISCOVERY_POLICY.md) documents all seven
executable operations, model bounds, anonymous transport identity and cleanup.
The same checkpoint resolves [Hetzner live drift](SPEC_LOCK.md#reviewed-live-drift-2026-09-10),
including the announced legacy-field removal. The review requirement covered
the complete range, not only the crates.io directory. It did not authorize publication.

Goal: implement the anonymous low-risk discovery foundation.

Deliverables: category list/detail and slug operations; keyword list/detail;
site metadata; front-page summary; complete request and response models; and
checked sync, local-async, and async execution paths.

Verification: source-derived wire fixtures, optional/null field handling,
pagination, unknown-field compatibility, malformed timestamps, oversized
collections, operation metadata, and transport-parity tests.

Exit criteria: all source-locked category, keyword, site metadata, and summary
rows are executable and independently documented.

Incremental pentest scope: Commit 8 discovery surface.

## Commit 9 - Crate Search And Metadata

Implementation status: incremental pentest and remediation retest passed at
`41fd2611ebe4468fca56e0ab12891d06eb06b622`; GitHub was confirmed green on
evidence checkpoint `38d493a17c6741691e676be16fa6ac341ed28642`.
The [permanent report](../security/pentest/cratesio-commit-9.md) records the
three resolved findings, verification and bounded availability caveat.
Comparison baseline: `71e3f972ee68995be7b0be048dc7a856c5f1a611`.
The [catalog contract](CRATESIO_CATALOG_POLICY.md) records all three source
operations, the stable Cargo response profile, include/schema rules and limits.
Anonymous execution supports blocking/local/Send async. Commit 9 offered
API-token list execution through a checked blocking callback. Commit 20 added
integrated token execution in all three modes without converting raw tokens to
Bearer headers. Version expansions are source-schema-checked protected field
views; Commit 10 added standalone version endpoints.
Live crates.io and Hetzner source checks found no drift on 2026-09-11.
Implementation commit: `a9bce255`. The [local qualification record](CRATESIO_CATALOG_POLICY.md#local-qualification)
records repository, compatibility, platform, package, source and freshness
checks. The review requirement covered the complete range from the comparison
baseline through the checkpoint, including qualification-only documentation.

Goal: implement crate discovery and single-crate metadata without bulk crawling.

Deliverables: crate search/list, literal `new` crate lookup, named crate lookup,
include selectors, sort and pagination models, crate links, and checked response
decoders that preserve forward-compatible fields where required.

Verification: stable Cargo search fixtures plus crates.io extensions; `new`
literal versus crate-name routing; relevance-page limits; empty and maximum
queries; include expansion; malformed links; anonymous versus optional-token
execution; and one-request-per-second workflow tests.

Exit criteria: every source-locked crate search and metadata operation is
executable without encouraging API use where the sparse index is more suitable.

Incremental pentest scope: Commit 9 crate discovery and metadata surface.

## Commit 10 - Versions, Dependencies, Authors, And Readmes

Implementation status: accepted after green pentest/retest and GitHub.
The [checkpoint report](../security/pentest/cratesio-commit-10.md) closes F1
at `94c004b2`. Accepted evidence checkpoint `51a7d946` is the Commit 11 baseline.
Comparison baseline: `38d493a17c6741691e676be16fa6ac341ed28642`.
The [version contract](CRATESIO_VERSION_POLICY.md) records all five operations,
seek-only bounded listing, deprecated authors and the JSON README location
profile. HTML is separate untrusted static content, not JSON from this API.
The [source refresh](CRATESIO_SOURCE_LOCK.md#reviewed-drift-2026-09-15) covers
the owner-schema and deployed policy-byte changes without enabling ownership.
Maintenance also updates rustls to `0.23.45` for GHSA-2mjx-qc3c-rqvc; its three
lockfile changes, SBOM refresh and transport checks belong to this pentest range.

Goal: cover the complete version-detail graph with bounded decoding.

Deliverables: version list/detail, dependency, author, and README operations;
dependency kind, requirement, feature, target, checksum, license, links, and
publication metadata models; and explicit text-versus-JSON response handling.
The reviewed README API profile is a JSON URL object; HTML and default redirects
are rejected by this client rather than implicitly fetched or rendered.

Verification: SemVer and requirement edge cases, duplicate dependencies,
feature and target bounds, checksum syntax, null/omitted differences, README
content types and sizes, archived fields, unknown enum values, and transport
parity.

Exit criteria: every source-locked version, dependency, author, and README row
is executable with no unbounded allocation or lossy schema interpretation.

Incremental pentest scope: Commit 10 version-detail surface.

## Commit 11 - Downloads, Statistics, And Reverse Dependencies

Implementation status: accepted after incremental pentest and GitHub approval.
The [checkpoint report](../security/pentest/cratesio-commit-11.md) records no
confirmed security findings and preserves the adapter/storage qualification boundaries.
Comparison baseline: `51a7d946`.
The [download contract](CRATESIO_DOWNLOAD_POLICY.md) records the four JSON
operations, static streaming adapter/checksum hooks, limits and source choices.
Consumer installation examples use `cargo add`; audited workspace pins stay exact.
The crates.io lock refresh was documentation-only. The new Hetzner network-members
endpoint was detected but not accepted into the Hetzner coverage lock until
Commit 22; see the same contract's drift record.

Goal: implement artifact and usage reads without credential forwarding or bulk
API misuse.

Deliverables: version download, crate/version download-count, and reverse
dependency operations; bounded binary response streaming; redirect and checksum
hooks; static-CDN guidance; and models for time buckets and reverse dependency
pagination.

Verification: cross-authority redirect stripping, length mismatch, truncation,
oversized artifact, partial read, cancellation, caller buffer exhaustion,
malformed statistics, deep pagination, and API-versus-static-source workflow
tests.

Exit criteria: crate artifacts can be streamed without buffering the complete
body, credentials never reach the static authority, and all three read areas
are documented with their preferred data source.

Incremental pentest scope: Commit 11 artifact,
statistics, and reverse-dependency surface.

## Commit 12 - Public Users, Teams, And Ownership Reads

Implementation status: incremental pentest passed at `7d98a087`; the user
confirmed GitHub green on evidence checkpoint `7d4c147b`.
The [checkpoint report](../security/pentest/cratesio-commit-12.md) records no
confirmed security findings or fundamental coding flaws in the reviewed increment.
Baseline: accepted Commit 11 evidence `5c925018`.
The [public account contract](CRATESIO_ACCOUNT_POLICY.md) records all six GETs,
source projections, namespace checks, bounded metadata and shared execution.

Goal: complete anonymous identity and ownership inspection.

Deliverables: user lookup and statistics, team lookup, combined owner list,
user-owner list, and team-owner list operations; typed owner distinctions; and
bounded account metadata.

Verification: user/team namespace collisions, case and encoding behavior,
unknown or deleted identities, duplicate owners, private/null fields, oversized
owner lists, route construction, and response identity tests.

Exit criteria: every source-locked public user, team, and ownership read is
executable without implying mutation authority.

Incremental pentest scope: Commit 12 public identity and ownership surface.

## Commit 13 - Authenticated Personal Workflows

Goal: implement user-scoped actions with explicit intent and token sensitivity.

Deliverables: follow/unfollow, invitation accept/decline, tokenized invitation
acceptance, email-notification update, email confirmation/resend, and user
settings update operations; action-specific permits; and one-time token
redaction from paths and diagnostics.

Verification: wrong-user and wrong-crate binding, expired or malformed one-time
tokens, repeated acceptance, conflicting updates, email state transitions,
follow idempotency classification, destructive confirmation, and credential
scope tests.

Exit criteria: every source-locked personal workflow is executable only with
the correct credential and explicit action authority, and token-bearing paths
remain redacted.

Incremental pentest scope: Commit 13 authenticated personal workflow surface.

Implementation checkpoint: [personal workflow contract](CRATESIO_PERSONAL_POLICY.md).
Eight operations used exact consumed permits and a trusted blocking adapter
callback. Commit 20 added bundled authenticated and async execution without
manual HTTP assembly. The deprecated notification body's source
exception and non-atomic upstream user-update behavior are documented explicitly.
Maintenance includes all four lockfiles, isolated parser tooling, the fuzz
nightly and auxiliary-manifest freshness regressions. Review scope included the
whole diff from `7d4c147b`, not only the personal-workflow directory.
Accepted after remediation, clean pentest and GitHub at `9a1f2020`; see the
[checkpoint report](../security/pentest/cratesio-commit-13.md).

## Commit 14 - API Token Inspection And Revocation

Implementation checkpoint: [token contract](CRATESIO_TOKEN_POLICY.md).
All three public operations use consumed permits and a trusted blocking
credential-adapter callback. Exact empty 204 self-revocation is separate from
the JSON response boundary. Commit 20 added bundled authenticated and async
execution. Commit 14 was accepted after remediation, clean pentest and GitHub at
`fae5b5a1`; see the [checkpoint report](../security/pentest/cratesio-commit-14.md).

Goal: support the complete public token-management surface without inventing an
undocumented token-creation API.

Deliverables: token lookup by ID, token revocation by ID, and current-token
revocation; scope and expiry models; explicit destructive permits; and safe
rotation guidance that separates replacement provisioning from revocation.

Verification: self-revocation, stale IDs, scope omission, malformed expiry,
replay, wrong-token authority, retry prohibition, redacted responses, and
compile-fail tests requiring destructive authorization.

Exit criteria: all three source-locked token operations are executable, token
creation remains explicitly out of scope, and revocation cannot be retried or
triggered implicitly.

Incremental pentest scope: Commit 14 API-token management surface.

## Commit 15 - Crate And Version Settings Mutations

Implementation checkpoint: [settings contract](CRATESIO_SETTINGS_POLICY.md).
Accepted after clean pentest and GitHub at `42e534bd`; see the
[checkpoint report](../security/pentest/cratesio-commit-15.md).

Goal: implement metadata changes without ambiguous partial-update behavior.

Deliverables: crate settings update and version settings update operations;
typed `trustpub_only`, `yanked` and `yank_message` patch fields; no empty
patch constructor; validation for conflicting patches; mutation permits; and
checked postcondition models. Message replacement/clearing is explicit because
upstream omission and null both clear it. No invented description, URL or
archived-state write API; those remain bounded response metadata only.

Verification: omitted versus null fields, archived response metadata, description
and URL response bounds, version identity mismatch, no-op updates, concurrent modification,
retry classification, wrong crate scope, and response validation.

Exit criteria: both source-locked settings operations require explicit mutation
authority and cannot silently clear fields or target another crate/version.

Incremental pentest scope: Commit 15 crate and version settings surface.

## Commit 16 - Ownership Mutations

Implementation checkpoint: [ownership contract](CRATESIO_OWNERSHIP_POLICY.md).
Accepted checkpoint: `9fabe832`; the user confirmed remediation retest and
GitHub green before authorizing Commit 17. The current
OpenAPI describes qualified user namespaces missing in the older controller
pin; a supplemental controller pin records their semantics without changing
unrelated source locks. Human-readable acknowledgements do not expose per-user
acceptance, invitation IDs or proof of email delivery.

Goal: implement owner changes while preventing accidental lockout and identity
confusion.

Deliverables: Cargo-compatible add/remove owner requests; crate-bound owner
identities; mutation and destructive permits; invitation-result models; and
optional preflight hooks for current ownership state.

Verification: empty and duplicate owner lists, user/team ambiguity, self and
last-owner removal policy, pending invitations, partial failures, retries,
wrong-crate scopes, 200-with-errors, and exact Cargo wire fixtures.

Exit criteria: add and remove owner operations match both source locks, removal
is never implicit or automatically retried, and contradictory provider results
fail closed.

Incremental pentest scope: Commit 16 ownership mutation surface.

## Commit 17 - Yank And Unyank

Implementation checkpoint: [yank contract](CRATESIO_YANK_POLICY.md).
Incremental pentest baseline: `9fabe832`; [accepted at `04f24c38`](../security/pentest/cratesio-commit-17.md).
Cargo acknowledgements are separate from explicitly requested, identity-checked
version snapshots. Neither proves index propagation or prevents concurrent edits.

Goal: implement reversible publication visibility changes with exact Cargo
compatibility.

Deliverables: yank and unyank requests; crate/version binding; mutation permits;
idempotency and retry classifications; success-envelope checks; and workflows
that expose the resulting state rather than assuming it.

Verification: method/path golden tests, malformed versions, repeated actions,
wrong crate scope, stale state, 200-with-errors, contradictory `ok` values,
timeouts after send, and Cargo-compatible fixtures.

Exit criteria: both source-locked operations are executable, require explicit
authority, and never infer success solely from an HTTP status.

Incremental pentest scope: Commit 17 yank and unyank surface.

## Commit 18 - Publish Metadata And Binary Framing

Implementation checkpoint: [publish contract](CRATESIO_PUBLISH_POLICY.md).
Incremental pentest baseline: `04f24c38`; [accepted at `ddb12f74`](../security/pentest/cratesio-commit-18.md).
Commit 18 used an explicitly trusted blocking streaming callback; Commit 20
added bundled and async execution. Metadata validation is a bounded
conservative profile, not Cargo packaging or archive-manifest verification.

Goal: implement the stable Cargo publish protocol without reimplementing Cargo
packaging or making publish retryable.

Deliverables: complete source-locked publish metadata and warning models;
dependency, feature, target, license, link, and Rust-version validation; exact
little-endian length framing; caller-buffer and streaming package sources;
overflow and size limits; publish permit; and API-token and trusted-publishing
credential variants.

Verification: byte-for-byte Cargo fixtures; zero, boundary, truncated, and
overflowed lengths; malformed metadata; duplicate and renamed dependencies;
invalid features/targets/licenses; archive read failure; cancellation; timeout
after send; warning decoding; no automatic retry; and secret cleanup.

Exit criteria: a caller-provided `.crate` artifact can be published through the
exact stable protocol, package bytes need not be fully duplicated in memory,
and no API can publish without explicit one-shot authority.

Incremental pentest scope: Commit 18 publish and binary-framing surface.

## Commit 19 - Trusted Publishing

Implementation checkpoint: [trusted publishing policy](CRATESIO_TRUSTED_PUBLISHING_POLICY.md).
Incremental pentest baseline: `ddb12f74`; [accepted at `f49b7712`](../security/pentest/cratesio-commit-19.md).
All eight operations used explicit single-attempt blocking adapter execution;
Commit 20 added bundled and async execution. OIDC preflight is deliberately unverified;
only crates.io authenticates assertions. Temporary-token time and intended-crate
restrictions are local policy, not scope/expiry claims returned by the registry.

Goal: support the complete source-locked GitHub and GitLab trusted-publishing
surface without treating OIDC assertions as ordinary text.

Deliverables: list/create/delete GitHub configurations; list/create/delete
GitLab configurations; OIDC assertion exchange; temporary token revocation;
repository, workflow, environment, namespace, project, and crate-bound models;
and temporary-token lifetime and erasure policy.

Verification: issuer/audience/provider mix-ups, repository and namespace
confusion, wildcard rejection, missing claims, oversized assertions, malformed
responses, expired temporary tokens, revoke-after-publish, wrong credential
scheme, duplicate configuration, deletion authority, and redaction tests.

Exit criteria: all eight source-locked trusted-publishing operations are
executable, temporary credentials cannot escape their context, and the SDK does
not claim to authenticate or cryptographically validate an external OIDC token.

Incremental pentest scope: Commit 19 trusted publishing surface.

## Commit 20 - Unified Client And Cargo Compatibility

Goal: make the checked path the easiest path for every admitted operation.

Implementation status: [incremental pentest](../security/pentest/cratesio-commit-20.md)
and GitHub checks passed at `df5892e7`.
Local repository, complete compiler/platform, live source, dependency and SBOM
qualification passed on 2026-09-26; see the final checkpoint in the ledger.
The first working increment added the blocking registry facade,
explicit destination-bound raw authorization,
official transport constructors, live anonymous artifact reads and SHA-256.
See [the implementation ledger](CRATESIO_UNIFIED_CLIENT.md) for the tested
components and the distinction between local checks and independent acceptance.
The second increment added guarded local/Send async execution for the reads
and permits available then, including explicit API-token catalog requests.
The storage increment added real Unix filesystem qualification for transactional
downloads, including cancellation and non-overwriting publication failure.
The upload increment added bundled blocking/local/Send Cargo publication with
live bounded raw transport, without a caller HTTP callback. Final qualification
covered the integrated 51-operation and documented Cargo-compatibility gates.
The secret-path increment enabled consumed confirmation and invitation tokens
in all modes, with protected URI staging and exact-wire/lifetime regressions.
At Commit 20, generated runtime coverage measured 51/51 operation rows in all three
facade modes. Publication had integrated witnesses for both credential kinds;
the strict checker passed. These are executable fixtures, not live mutations
or a coverage claim based only on trait implementations. Independent fixtures
qualified all seven Cargo request contracts, including exact authorization,
media types and framing. They retain the documented strict crates.io versus
minimal Cargo publish-response distinction, without widening the decoder.
The Cargo cross-check included an explicit owner-list compatibility profile:
its authenticated request and minimal response differ from the anonymous,
website-schema account operation. Three-mode independent fixtures preserve that
operation's existing security boundary and were required for final qualification.

Dependency follow-up from Commit 18 was admitted in the Commit 20 foundation:
`rustls-platform-verifier 0.7.1` and its Android helper `0.2.0` were recorded in
the affected locks, dependency-review digest and SBOM evidence. This did not
add Android bundled-transport qualification. Final freshness and platform
checks passed at this checkpoint and had to run again before release.

Deliverables: official crates.io client constructors; operation-to-prepared
request bindings for all 51 rows; automatic method, target, headers, body,
response bound, and decoder selection; sync, local-async, async, raw, and
streaming execution parity; and higher-level Cargo-compatible publish, owner,
yank, unyank, and search workflows.

Commit 20 integrated a provider-neutral bundled streaming transport and
reviewed SHA-256 implementation with `ArtifactDownload` from Commit 11,
without a new provider helper crate. Contract-only or buffered-download
substitutes did not satisfy this exit gate. Adapter conformance required actual
loopback HTTP streaming, redirect rejection, truncated bodies, deadlines and
cancellation. Transactional storage tests covered cancellation and commit failure:
tentative bytes must remain hidden and be discarded on abort.

Verification: generated coverage assertions against the operation matrix;
compile-checked examples; credential and permit routing; shared concurrent rate
limiting; cancellation; partial transport writes; checked response decoding;
and byte-for-byte comparison with Cargo's seven stable contracts.

Exit criteria: no supported operation requires manual HTTP assembly, all 51
matrix rows execute through the official client, and the seven stable Cargo
operations have independently verified compatibility evidence.

Incremental pentest scope: Commit 20 unified client
and Cargo-compatibility surface.

## Commit 21 - Live Evidence, Fuzzing, And Platform Qualification

Implementation status: accepted pentest/retest and GitHub at `cbcaf17f`.
The checkpoint adds an operator-only read harness, protected stdin input,
actual CI rejection probes, four provider fuzz targets with shared deterministic
tests, a 128-case OpenAPI mutation campaign and reproducible archive checks.
See [the qualification ledger](CRATESIO_QUALIFICATION.md) for completed local
gates, operator-authorized live mutation evidence, manual cleanup and the
Hetzner drift subsequently resolved in Commit 22. Commit 21 did not authorize publication.

Goal: produce current adversarial and platform evidence without granting CI
publication or account-mutation authority.

Deliverables: anonymous and least-scope live read harnesses; mock-only mutation,
publish, ownership, yank, token, and trusted-publishing staging; fuzz targets for
OpenAPI drift, paths, queries, pagination, JSON, publish framing, redirects,
tokens, and downloads; portable-target checks; SBOMs; and package verification.

Verification: full fuzz build and bounded campaigns, deterministic regression
corpora, no-secret CI proof, one-request-per-second live scheduling, identifying
user-agent checks, MSRV/stable/platform matrices, dependency review, advisory
checks, file-length policy, package contents, fresh SBOMs, and reproducible
archives.

Exit criteria: every public support, policy, platform, dependency, and live
claim has executable evidence, and CI cannot publish, mutate, revoke, yank, or
change ownership on crates.io.

Incremental pentest scope: Commit 21 qualification surface.

## Commit 22 - Scope Freeze And Release Candidate

Cross-provider prerequisite: the live Hetzner gates had to pass before qualification.
The [September drift](SPEC_LOCK.md#reviewed-live-drift-2026-09-10) was resolved
with schema, fixture and compatibility changes in Commit 8.
Do not treat passing crates.io source checks as evidence that Hetzner is current.
Commit 21's 2026-09-26 live check detected new drift: Cloud active-operation
count 209 versus locked 208, and a changed changelog digest. Resolution required
reviewing the new Network members endpoint, Primary IP unassigned-assignee
semantics and deprecation notices against the full live schemas, with updated
models, tests and evidence. A changed hash alone was insufficient.

Implementation and evidence: [candidate ledger](CRATESIO_CANDIDATE.md).
The September 26 source refresh implements the Network members operation and
records the already-validated Primary IP semantics; all live Hetzner source
gates and candidate-wide local qualification passed. Full-service review and
focused remediation retest passed; see [the release report](../security/pentest/v1.1.0.md).

Goal: freeze and qualify the complete selected crates.io integration without
adding features.

Deliverables: final 51-operation matrix; exact stable/experimental
classification; zero unclassified or model-only rows; provider README and
examples; threat model; authentication, access-policy, retry, mutation,
publishing, live-test, drift, deprecation, migration, and platform documentation;
release notes; provenance; and one candidate gate composing all prior gates.

Verification: rerun all 22 commit gates, live source and policy drift, full
workspace and provider tests, every execution mode, Cargo compatibility,
fuzz/adversarial suites, MSRV/platform matrices, dependency and SBOM checks,
public API and SemVer review, package reproduction from two clean clones, and
green GitHub CI and CodeQL.

Exit criteria: all 51 Commit 1 rows are executable and documented; every
excluded surface has a precise reason; no API, dependency, feature, or scope
change occurs after qualification; and the candidate can receive a version only
after a separate release decision.

Release requirements: full-service pentest of the exact Commit 22 candidate,
remediation and retesting of every finding, a complete release-gate rerun,
and green GitHub CI and CodeQL before version selection, tag signing or
publication.

## Deferred Surfaces

Commit 1 recorded the following exclusions for `1.1.0`:

- crates.io private OpenAPI operations and undocumented backend routes;
- browser session-cookie ingestion and web-frontend session automation;
- implementing a Cargo registry server, sparse index server, or mirror;
- creating or packaging `.crate` archives from a source workspace;
- legacy Git index cloning and sparse-index bulk synchronization;
- RSS and database-dump parsers;
- automatic publication retries or unattended mutation workflows; and
- any public operation added after the Commit 1 source lock.

Deferral is not permanent rejection. A later release can add a source-locked
surface through a separate commit plan after its protocol, security, policy,
and maintenance costs are reviewed.

These exclusions distinguish a client SDK from website automation, Cargo archive
creation and registry hosting or mirroring. Publishing an existing archive is
supported; creating that archive from a workspace remains Cargo's responsibility.
New upstream operations are detected by drift checks, not automatically admitted.
Automatic mutation retries are excluded because a failed exchange can conceal a
successful server-side mutation; callers must reconcile the outcome first.

Bypassing official API rate limits or identifying-user-agent requirements is
unsupported, not deferred. Future features must preserve those policy boundaries.

## Release Decision

The [release table](CRATE_VERSION_MATRIX.md#v110-release-table) records the
coordinated `1.1.0` release of six SDK packages, including the first
`cloud-sdk-cratesio`, under the workspace's
[independent versioning policy](CRATE_VERSION_MATRIX.md#version-rules).
The [candidate record](CRATESIO_CANDIDATE.md) and
[review report](../security/pentest/v1.1.0.md) document qualification, not
publication approval. The candidate version alone did not authorize a release.

The [current package matrix](CRATE_VERSION_MATRIX.md) distinguishes the
published `1.1.4` baseline from the unpublished `1.2.0` Scaleway candidate.
The [release plan](../release-crates.toml) selects no packages for upload.
