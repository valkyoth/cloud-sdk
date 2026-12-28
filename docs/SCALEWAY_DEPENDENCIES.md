# Scaleway Dependency Review

## v0.0.0

Branch-only evidence relative to `v1.1.4`. The provider is not published.
The placeholder version is not a proposed release. Before publication,
review all four lockfiles again against the then-current mainline release.

The provider adds a path package using the existing core and the workspace's
optional Serde. Serde JSON is test-only. No new registry package, TLS stack,
runtime or build dependency is in its default graph. Source parsing uses the
existing isolated tooling workspace, not a provider build script.

The provider uses the existing sanitization wrapper already in the core
graph for scratch buffers; `alloc` adds protected token and JSON storage.
Its default features remain off. Scoped access,
rotation and last-reference cleanup are covered in the
[credential policy](SCALEWAY_CREDENTIALS.md).

The two optional native adapters select existing `cloud-sdk-reqwest` features
on supported systems. Only these features require networking. The existing
`cloud-sdk-testkit` is used in tests, not as a runtime dependency. The
[X-Auth-Token adapter](SCALEWAY_NAMED_HEADER.md) admits a single protected
extension field after endpoint and credential verification.

The opt-in `sigv4` feature uses RustCrypto `hmac 0.13.0` with the existing
`sha2 0.11.3` and `base64-ng 2.1.4` pins. The new transitive crates are
`ctutils 0.4.9` and `cmov 0.5.4` via `digest`. No SDK code imports `zeroize`;
RustCrypto's private state cleanup uses the existing transitive dependency
via `digest` and `block-buffer`. SDK buffers use `cloud-sdk-sanitization`.
[Signing evidence](SCALEWAY_SIGNING.md) includes published test vectors
and an independent Python implementation for synthetic requests.

Checkpoint 10 enables the existing exact `base64-ng` dependency under
`alloc` to encode registry Basic credentials. The no-feature provider graph
does not include it. Checkpoint 11 uses `xmlparser` 0.13.6 as a tokenizer
only, no default features, no transitive dependencies and no I/O. It
does not validate matching tags or namespaces. Our bounded reader enforces
the root, tag stack, names, attributes and namespaces and rejects DTDs and
custom entities. Regression cases cover malformed and truncated inputs,
oversized fields, external entities and mismatched tags. See
[wire formats](SCALEWAY_WIRE.md).

The isolated `scaleway-patterns` tool compiles reviewed schema patterns for offline generation. `regex-automata` and `regex-syntax` are not dependencies of any published crate. See [the checker admission](dependency-admission-prepared-coverage.md).

The optional `s3` feature reuses the exact workspace `md-5 0.11.0`
for the S3 `Content-MD5` wire field. This is a protocol checksum only,
not a security decision. Signed payloads use SHA-256 and SigV4;
object verification never treats MD5 or an ETag as authoritative.
[Multi-object deletion](https://docs.aws.amazon.com/AmazonS3/latest/API/API_DeleteObjects.html)
is one operation requiring the legacy field. The implementation uses
`SecretBuffer` for checksum scratch and enables the digest library's
own state cleanup. No additional package or default dependency is admitted.

Bucket policy parsing and encoding also use the existing pinned Serde and
serde_json with allocation and no default features under `s3`. This changes
neither the resolved package versions nor the default feature graph.

The opt-in `remote-read` and `ingestion` features share `prost` 0.14.6
(Apache-2.0) without derives, generators or `std`, and `pacn` 0.1.0 (MIT)
without default features. Both are exactly pinned with registry checksums.
Prost framing uses the existing `bytes` package. Pacn contributes no
transitive package. [Remote Read](SCALEWAY_REMOTE_READ.md) preflights
the raw Snappy block length, bounds both compressed and expanded bytes
and clears private buffers even on decoder failure. Ingestion uses
caller-bounded encoders. Neither dependency reaches the default graph.

The isolated C77 Unix integration test reuses [rustix](dependency-admission-rustix.md) only as a development dependency for descriptor-relative metadata checks. There is no credential discovery in the library or live test execution in CI.

The non-publishing fuzz package selects the Scaleway provider, testkit and offline protocol codecs for 16 new targets. No live credentials, cloud transport feature, remote provider or additional direct third-party dependency is needed.

| Lockfile | Package | Previous record digest | Current record digest |
| --- | --- | --- | --- |
| `Cargo.lock` | `block-buffer` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` | `bae5f3b438d1eda29212de07c5f84901d4f2cea98e17bec46897bde10651803d` |
| `Cargo.lock` | `cloud-sdk-scaleway` | `-` | `9455a997b70a6217bc14fb42b37ca996a46912b3378153fb0f962ed77b46c370` |
| `Cargo.lock` | `cmov` | `-` | `7f0fb59ab85e4954ac6eb0c65a3b8bb9124564cb853c99eeb5218b165a896f2e` |
| `Cargo.lock` | `ctutils` | `-` | `a3e1887c858e2982c670636300b85b23477c7d3eb1f222993cb73f707f8a6e25` |
| `Cargo.lock` | `digest` | `c59c590efc1a9b0cc1ea40018560d1b7c38f94cfe8c41228a217ef47b61117da` | `c3645de93ab69b26f17a634fdf09b6a655aee39379a32eb02728ae902fa8e5ce` |
| `Cargo.lock` | `hmac` | `-` | `7298628d34e7a552fe324acf6f6acfc9ca617d4b889abb5f839b3ccdc7140c6c` |
| `Cargo.lock` | `pacn` | `-` | `f0754ed727573f217796f5a6d2cb6b7795a82f5e0030467906535ae62ace9f67` |
| `Cargo.lock` | `prost` | `-` | `18d90dbe08c8512d7da8a1b0188857e2c10a129ead75a7c6a23bbff958941cbe` |
| `Cargo.lock` | `xmlparser` | `-` | `5cff5d26e8f35a396ba47cc345d819f6b91be8ca7b3a53d41245a53c4840538b` |
| `fuzz/Cargo.lock` | `block-buffer` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` | `bae5f3b438d1eda29212de07c5f84901d4f2cea98e17bec46897bde10651803d` |
| `fuzz/Cargo.lock` | `cloud-sdk-fuzz` | `31e6aca85a9aa36388f20cf7fc4d6daa172a8c533a397ff2cba52d816c947f07` | `1935c696f5154579e32b2d714ad5a6228880275b01b0ee5340ba638f360f08fa` |
| `fuzz/Cargo.lock` | `cloud-sdk-scaleway` | `-` | `8197cebaef41e58a3810109eb2920ade17f5a554e99f492d7b0546dd82291002` |
| `fuzz/Cargo.lock` | `cloud-sdk-testkit` | `-` | `4bbcb31a2bf6d0ac407cd25db1fe3454bbbd8d3d0d03f352fbababb00b635448` |
| `fuzz/Cargo.lock` | `cmov` | `-` | `7f0fb59ab85e4954ac6eb0c65a3b8bb9124564cb853c99eeb5218b165a896f2e` |
| `fuzz/Cargo.lock` | `ctutils` | `-` | `a3e1887c858e2982c670636300b85b23477c7d3eb1f222993cb73f707f8a6e25` |
| `fuzz/Cargo.lock` | `digest` | `c59c590efc1a9b0cc1ea40018560d1b7c38f94cfe8c41228a217ef47b61117da` | `c3645de93ab69b26f17a634fdf09b6a655aee39379a32eb02728ae902fa8e5ce` |
| `fuzz/Cargo.lock` | `hmac` | `-` | `7298628d34e7a552fe324acf6f6acfc9ca617d4b889abb5f839b3ccdc7140c6c` |
| `fuzz/Cargo.lock` | `pacn` | `-` | `f0754ed727573f217796f5a6d2cb6b7795a82f5e0030467906535ae62ace9f67` |
| `fuzz/Cargo.lock` | `prost` | `-` | `18d90dbe08c8512d7da8a1b0188857e2c10a129ead75a7c6a23bbff958941cbe` |
| `fuzz/Cargo.lock` | `xmlparser` | `-` | `5cff5d26e8f35a396ba47cc345d819f6b91be8ca7b3a53d41245a53c4840538b` |
| `tools/prepared-coverage-check/Cargo.lock` | `cloud-sdk-prepared-coverage-check` | `7f8e0e55c47f30ac3f7d9a7cf2d753e04c62239a97ead769cb6286b1f93fba40` | `d50d8671f1bc1c5df0a2d433c6bbfbf635e75dfb67324ec02539dfa81e0715c3` |
| `tools/prepared-coverage-check/Cargo.lock` | `regex-automata` | `-` | `14ee55e6d1ceff6cf3aead85996495dde5b955093259c428953213c5e4755b46` |
| `tools/prepared-coverage-check/Cargo.lock` | `regex-syntax` | `-` | `92b673328c1ab928f9d8ba7d4b4a8be2b309ad925dd57f547503fdf758c9441b` |
