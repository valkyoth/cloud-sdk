# Scaleway Dependency Review

## v0.0.0

Branch-only evidence relative to `v1.1.4`. The provider is not published.
The placeholder version is not a proposed release. Before publication,
review all four lockfiles again against the then-current mainline release.

The provider adds a path package using the existing core and the workspace's
optional Serde. Serde JSON is test-only. No new registry package, TLS stack,
runtime or build dependency is in its default graph. Source parsing uses the
existing isolated tooling workspace, not a provider build script.

The `alloc` facility admits the workspace's existing sanitization wrapper
for protected token storage. Its default features remain off. Scoped access,
rotation and last-reference cleanup are covered in the
[credential policy](SCALEWAY_CREDENTIALS.md).

The two optional native adapters select existing `cloud-sdk-reqwest` features
on supported systems. Only these features require networking. The existing
`cloud-sdk-testkit` is used in tests, not as a runtime dependency. The
[X-Auth-Token adapter](SCALEWAY_NAMED_HEADER.md) admits a single protected
extension field after endpoint and credential verification.

| Lockfile | Package | Previous record digest | Current record digest |
| --- | --- | --- | --- |
| `Cargo.lock` | `cloud-sdk-scaleway` | `-` | `73efe2c3f800ab263c0f44a6903813d7d32cccc742b18cb39a23c282e39fcc1c` |
