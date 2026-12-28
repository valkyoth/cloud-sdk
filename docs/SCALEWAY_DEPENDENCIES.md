# Scaleway Dependency Review

## v0.0.0

Branch-only evidence relative to `v1.1.4`. The provider is not published.
The placeholder version is not a proposed release. Before publication,
review all four lockfiles again against the then-current mainline release.

The provider adds a path package using the existing core and the workspace's
optional Serde. Serde JSON is test-only. No new registry package, TLS stack,
runtime or build dependency is in its default graph. Source parsing uses the
existing isolated tooling workspace, not a provider build script.

| Lockfile | Package | Previous record digest | Current record digest |
| --- | --- | --- | --- |
| `Cargo.lock` | `cloud-sdk-scaleway` | `-` | `9586af0634f52ccc1df3d554193602bb11aebca9c7beefd5749636dad6462edd` |
