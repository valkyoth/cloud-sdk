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

| Lockfile | Package | Previous record digest | Current record digest |
| --- | --- | --- | --- |
| `Cargo.lock` | `cloud-sdk-scaleway` | `-` | `e9883d463f368dbdbf7f11175dcc8a762ce01555104ac70e83b4d84f6d058496` |
