# crates.io Token Management

`accounts::tokens` provides three public API-token operations. Protected
models require `alloc`. Pass a `TokenPermit` to [`RegistryClient`](CRATESIO_UNIFIED_CLIENT.md)
for blocking, local async or Send async execution. The original trusted
credential-adapter callback requires `blocking`. Commit 14 added no dependency
or feature.

## Source Contract

The OpenAPI projection is checked by `scripts/generate_cratesio_tokens.py`
in both CI's local check gate and the final release gate. It binds operation
names, methods, paths, success statuses and body contracts. Commit 14 pinned
`src/controllers/token.rs` at `9ae7f769cea32f38ebc2ea9ec2ce455b47641511`.
`scripts/check_cratesio_request_policy.py --fetch` verifies the
[current pin](CRATESIO_REQUEST_POLICY.md#source-contract).

| Operation | Request | Success |
| --- | --- | --- |
| `find_api_token` | GET `/api/v1/me/tokens/{id}` | 200 JSON, `api_token.id` matches the request |
| `revoke_api_token` | DELETE `/api/v1/me/tokens/{id}` | 200 empty JSON object |
| `revoke_current_api_token` | DELETE `/api/v1/tokens/current` | 204, no body or content-type/content-encoding |

The revoke-by-ID controller does not check its affected-row count. An
acknowledgement therefore does not prove that the ID existed, belonged to the
caller, or was previously active. Lookup does not expose revocation state and
does not prove usability. The server alone checks ownership and token authority.
Internal browser-cookie token creation and listing are deliberately excluded;
the public token API must not be expanded by guessing undocumented routes.

## Authority And Execution

`TokenPermit::inspect`, `confirm_revoke`, and `confirm_revoke_current` bind one
operation and its optional ID to one borrowed API credential. Execution consumes
the permit; it cannot be cloned, replayed or retained across credential rotation.
The latter two constructors are explicit destructive confirmations. Creating a
new permit is an explicit new intent, not a retry policy. Trusted-publishing
temporary tokens are a different credential type and cannot enter these APIs.

Production and staging remain fixed, separate origins. Execution shares the
process-wide admission gate with other clients, dispatches at most once and
never sleeps, retries, rotates or revokes implicitly. Provider errors and
Retry-After metadata use the existing bounded policy. Self-revocation checks
its exact empty success contract separately; other statuses cannot become
successful revocation. The lower-level JSON decoder cannot accept self-revocation.
Both the shared JSON policy and the empty-204 policy explicitly retain
`Content-Type` and `Content-Encoding`, so a policy-honoring adapter cannot discard
metadata needed by the validators. JSON accepts only absent or identity encoding; self-revocation
rejects any encoding header, including identity.

The callback is trusted to add sensitive Authorization exactly once, enforce
raw framing/body limits, send only to the bound executor, and disable redirects,
cookies and retries. The unified client uses the same JSON and empty
response policies. Async guards also clear scratch on unpolled or cancelled
futures. The [Commit 20 ledger](CRATESIO_UNIFIED_CLIENT.md) records bundled
integration qualification.
Credential and response scratch are cleared on success, errors and unwinding.
Process abort and caller-made copies remain outside that cleanup guarantee.

## Protected Metadata

Token names, crate patterns, timestamps and unknown fields retain protected,
redacted storage with scoped text access. Caller-made copies are caller-owned.
The source schema requires all seven metadata fields, including nullable fields;
omission never silently becomes unrestricted access. Null endpoint scopes mean
the provider's legacy scope; null crate scopes mean unrestricted crates. Empty
lists remain distinct. Scope metadata is never promoted to local authorization.

The original inspector exposes the five original typed variants and rejects
tokens carrying newer scopes. Use `TokenPermit::inspect_all_scopes` and
`TokenMetadata::all_endpoint_scopes` to inspect the complete validated
list, including `crate-owner-invitations`. Unknown wire values fail for source
review. Crate patterns remain inert bounded strings, not a local authorization
matcher. Each scope list is capped at 128 entries, names at 1024 bytes and crate
patterns at 256 bytes. Oversize data fails without truncation. RFC3339 timestamps
use the existing calendar validator; no current-time or expiry decision is
inferred. Exact input spelling is preserved, including offsets and null expiry.

## Rotation Guidance

1. Provision a replacement through the provider-supported external flow.
2. Protect and validate it against the intended origin and application workload.
3. Switch callers deliberately, accounting for concurrent in-flight requests.
4. Confirm revocation using the old credential or the known old token ID.
5. Clear locally owned credentials and caller buffers when no longer needed.

A timeout or malformed response may occur after the server revoked the token.
Do not automatically retry or roll back to that credential. Reconcile through
an independently authorized channel. These steps are not an atomic transaction,
and a lookup alone cannot establish that the replacement has sufficient scopes.

## Verification

Tests cover source contracts, exact verbs/targets, ID binding, required scope
fields, invalid dates, bounds, null/empty distinctions, malformed acknowledgements,
redaction, missing destructive permits, replay, credential rotation borrows,
wrong origins, storage limits, provider errors, no-retry behavior and cleanup.
No live authenticated read or destructive request is used in these tests.

The [Commit 14 review](../security/pentest/cratesio-commit-14.md) covered
`9a1f2020..fae5b5a1`. GitHub acceptance followed before Commit 15, without
authorizing a tag or publication. Known Hetzner drift was resolved separately
in [Commit 22](SPEC_LOCK.md#reviewed-live-drift-2026-09-26).

### Local Checkpoint Evidence

On 2026-09-25, `scripts/checks.sh` passed, including workspace tests, doctests,
warning-denied Clippy, package verification and security/documentation gates.
The provider passed 161 unit tests, two integration tests and 27 doctests with
all features; alloc-only passed 126 unit tests, two integration tests and 25
doctests. All twelve supported Rust versions (1.92.0 through 1.98.1), ten
portable targets and native transport checks passed. The clock/delay helper
stays in the existing std-gated shared execution boundary.

Live crates.io drift was clean; all 25 pinned implementation sources and the
token schema/status generator verified. All four SBOMs remain fresh. No
dependency manifest or lockfile changed. These are implementation-agent checks,
not independent pentest acceptance or release authorization.

The incremental pentest found a missing header-retention instruction. The
remediation retains encoding metadata in both policies and adds a policy-honoring
adapter regression for all three token operations, case-insensitive header names,
valid controls, rejection paths and scratch cleanup. Shared discovery executor
tests also assert retention across blocking and async execution. The regression
failed before the fix; remediation required an independent retest.

Remediation verification passed: `scripts/checks.sh`, all-feature provider tests
(162 unit tests, two integration tests and 27 doctests), Rust 1.92.0 all-feature
compilation, documentation links and all four SBOM freshness checks.

A follow-up review found that `Content-Type` also needed explicit retention:
transport media validation does not imply retaining the header for provider
validation. Both policies now retain it, including JSON error responses to
self-revocation; the forbidden media policy for successful 204 responses is
unchanged. The regression adapter now filters both media headers and covers
provider-error classification for every token operation, as well as success,
encoding rejection and cleanup. This regression failed before the fix.
The independent retest closed both header-retention findings.

Follow-up verification passed: the complete `scripts/checks.sh` suite,
all-feature provider tests, Rust 1.92.0 all-feature compilation and all four
SBOM freshness checks. No dependencies or public API changed.
