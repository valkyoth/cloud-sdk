# cloud-sdk 1.1.3

Security-Review: PENDING
Pentest: PENDING
Publication: PENDING

Maintenance release against `v1.1.2`. The [pentest and focused retest](../security/pentest/v1.1.3.md)
closed the dependency-admission documentation finding. The subsequent crates.io
release-track decoder change is pending independent retest.

All six packages target 1.1.3. Rust 1.100.1 is the development compiler;
1.100.0 remains in CI and the MSRV remains 1.92. Cargo Deny is updated to
0.22.2. The pinned checkout action still matches upstream v7.0.1.
The optional reqwest adapter no longer warns about its intentional core dependency.

## Upstream review, December 1

- Hetzner published ten Console operations for inference models, token types,
  token management and available models. The SDK now models 219 active
  operations. Creation and cost-cap updates require a cost permit; revocation
  requires a destructive permit. The key returned on creation is exposed only
  through protected storage. These are control-plane APIs
  for tokens and models, not the separate inference execution service.
  See the [provider announcement](https://docs.hetzner.cloud/changelog#2026-12-01-inference-api).
- Cloud's route list did not change. `GET /isos` and `GET /server_types`
  now support sorting through the catalog builder. The operation-bound query
  also supports bare `id` or `name` and repeated `sort` parameters in caller
  order, including explicit `:asc` and `:desc`.
  Existing response envelopes and modeled fields still match. The November 30
  changelog also retires Debian 11 for new servers. Robot's route check passed.
- crates.io's OpenAPI now requires release-track entries to include the highest
  version, yank status, a positive signed 64-bit count, and first and last
  publication timestamps. Incomplete or invalid entries are rejected. The
  Cargo reference is unchanged; the access policy page changed presentation
  without changing its visible text or link destinations. The refreshed
  inventory preserves all 53 operations and seven Cargo overlaps.
  The registry changed how it computes release tracks for filtered versions,
  recognizes `dep:` only as a prefix (as the SDK already does), and revised
  malformed-archive diagnostics.
  GitHub and GitLab trusted-publishing configuration routes now explicitly
  reject legacy API tokens. Use a scoped API token for these operations.
- Live qualification must pass before this candidate can be released. The
  source locks are not updated merely to acknowledge new upstream bytes.

The four lockfiles are refreshed. SPDX 0.13.6 is retained because 0.13.7
requires Rust 1.95.0; a patch release must not drop supported compilers.
