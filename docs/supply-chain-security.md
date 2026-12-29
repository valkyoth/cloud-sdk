# Supply Chain Security

Dependencies are denied by default until reviewed. New dependencies require:

- latest-version check;
- license review against `deny.toml`;
- maintenance and ownership review;
- default-feature review;
- no hidden `std`, transport, TLS, filesystem, clock, process, native-code, or
  secret-storage expansion in the main SDK default graph;
- tests for the behavior being admitted;
- documentation under `docs/dependency-admission-*.md`.

Every tag requires `cargo deny check`, `cargo audit`, and current SBOM evidence.
Every direct third-party workspace dependency uses an exact `=X.Y.Z`
requirement. `scripts/check_exact_dependency_pins.py` rejects broader or
unversioned direct requirements before lockfile and package evidence can pass.
Its release-only `--fetch` mode compares every exact pin with crates.io's
stable-version metadata under bounded HTTPS/no-redirect rules. This check is
separate from `cargo outdated`, whose resolution under exact requirements can
legitimately report a stale pin as current.
The release plan selects no packages during candidate review. On public
promotion, dependencies publish before their dependents. Consult the current
[package matrix](CRATE_VERSION_MATRIX.md) and [release runbook](RELEASE_RUNBOOK.md).
The workspace, fuzzing, feature-unification and parser-tool graphs have
separate lockfiles, advisory checks and SPDX inventories. The freshness gate
compares canonical SBOMs against committed evidence.

## Dependency boundaries

Use [Cargo.toml](../Cargo.toml) and the [lockfile](../Cargo.lock) for the
current pins. Consult the [dependency review](DEPENDENCY_REVIEW.md) for
changes since the previous tag. Historical admission versions describe the
graph at the time, not the current release.

- [Cleanup](dependency-admission-sanitization.md): `cloud-sdk-sanitization`
  is the only direct consumer of `sanitization`. The core requires this
  boundary even without features. Owned secret storage is opt-in.
- The core also uses `subtle` for comparisons in authentication, execution
  permits and retry handling. The [default graph](../README.md#trust-dashboard)
  is checked against Cargo across all targets.
- [Serialization](dependency-admission-serde.md): Serde and JSON support
  sit behind explicit provider features. The default SDK graph does not
  select them.
- [Hetzner SSH keys](dependency-admission-ssh-public-key.md): the provider's
  optional Serde feature admits bounded key decoding and legacy fingerprint
  compatibility. This does not authorize MD5 for new security decisions.
- [Scaleway](SCALEWAY_DEPENDENCIES.md): separate optional protocol features
  select signing, checksums, XML, compression and protobuf. They do not
  become dependencies of other providers.
- [Native transport](dependency-admission-reqwest.md): only opt-in features
  select the HTTP runtime, TLS stack or compiled `webpki-roots` snapshot.
  The crates.io and Scaleway adapters may enable these features explicitly;
  Hetzner accepts an application-supplied transport. See the
  [original snapshot decision](DEPENDENCY_REVIEW.md#v0240) and
  [current feature boundary](dependency-admission-reqwest.md#feature-boundary).
- [Local tooling](dependency-admission-prepared-coverage.md) and
  [Unix live fixtures](dependency-admission-rustix.md) are not SDK runtime
  dependencies.

FIPS dependencies and transport APIs are excluded from the active workspace.
The previous AWS-LC experiment remains recorded as historical evidence in
[`dependency-admission-reqwest-fips.md`](dependency-admission-reqwest-fips.md),
while [`FIPS_DEFERMENT.md`](FIPS_DEFERMENT.md) defines the conditions for any
future Brynja integration. Repository checks reject accidental reintroduction.

The opt-in Hetzner live harness separates build, privileged sealing, and
credential phases. Cargo and all build-time dependencies run only while the
token is absent or unmounted and no token-file variable is exported. Build
output remains explicitly untrusted until an administrator installs the staged
bundle into root-owned non-writable system paths with trusted absolute tools.
The root-owned authenticated runtime validates the installation and hashes and
executes the same open descriptor under a minimal environment; it never invokes
Cargo. Root ownership, not an attacker-replaceable adjacent digest, is the local
authenticity trust anchor. Detached signature provenance is not claimed.
