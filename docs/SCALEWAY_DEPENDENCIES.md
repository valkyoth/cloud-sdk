# Scaleway Dependency Review

## v1.2.0

Release evidence relative to published `v1.1.4`. All seven SDK packages
target `1.2.0`. The lockfile identity table includes internal version and
dependency changes. See the [package matrix](CRATE_VERSION_MATRIX.md) for publication order.

The provider adds a path package using the existing core and the workspace's
optional Serde. S3 also uses Serde JSON, otherwise only a dev dependency.
No new registry package, TLS stack,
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
The [pacn admission](dependency-admission-pacn.md) records the single-owner
risk, archive identity and conditions for retaining the codec.

The isolated C77 Unix integration test reuses [rustix](dependency-admission-rustix.md) only as a development dependency for descriptor-relative metadata checks. There is no credential discovery in the library or live test execution in CI.

Offline tests use the already locked [getrandom 0.4.4](https://docs.rs/getrandom/0.4.4/getrandom/fn.fill.html)
as a development dependency with default features disabled. It supplies
per-test password inputs and multipart checkpoint keys. Tests fail if the
operating system cannot supply randomness. There is no new runtime dependency
or entropy requirement for applications. Submission counters are not keys:
tests derive them from the session's last accepted number.

The non-publishing fuzz package selects the Scaleway provider, testkit and offline protocol codecs for 16 new targets. No live credentials, cloud transport feature, remote provider or additional direct third-party dependency is needed.

C79 updates the [transport](dependency-admission-reqwest.md) to the exact
Tokio 1.55.1 pin and aligns [isolated checkers](dependency-admission-prepared-coverage.md)
with Syn 3.0.12 and Saphyr / Saphyr Parser 0.5.0. These parser libraries
are not added to the SDK. The [fuzz package](dependency-admission-fuzzing.md)
uses nightly-2026-12-28; the provider MSRV remains 1.92.0.

The integration review moves the optional transport to reqwest 0.13.6,
hyper-util 0.1.23 and transitive tower-http 0.7.1. It removes an unused
crates.io Serde dependency. Hetzner's serde_json and all dependencies of the
unpublished OVHcloud harness are development dependencies only.
The harness selects the blocking adapter for its opt-in smoke test.
No provider default gains a transport, runtime or serializer.

| Lockfile | Package | Previous record digest | Current record digest |
| --- | --- | --- | --- |
| `Cargo.lock` | `block-buffer` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` | `bae5f3b438d1eda29212de07c5f84901d4f2cea98e17bec46897bde10651803d` |
| `Cargo.lock` | `cloud-sdk` | `b38bf9fd1de1776f04a64fbf7a2d5e20373009ae88171a3545006a367e47ff44` | `4649f0e2eb0f3a71d55da807b5922facf600df15fe191096d4acce120dbbb65d` |
| `Cargo.lock` | `cloud-sdk-cratesio` | `c41404e8e1e8396a88196c46a073efbe21629c6693e8c2b2565de66401cd09ad` | `10fed4f92bddd5298403cd12296825aa0e8df61190333e744bc98167441bd396` |
| `Cargo.lock` | `cloud-sdk-hetzner` | `ec5aa71fbc7f7147db4c4097aa7ad63de5e3ab301f3a54f38540d984409807ff` | `52b5cf330b619084112f6159b9150c459bbab400b7e7b16721d0dc18fdf969fb` |
| `Cargo.lock` | `cloud-sdk-reqwest` | `d10aa563e9ebd2511d0056b0a21d67ed6208c277a2bfc814c08097156b117a8c` | `0252f79be64b923c934d0a946fe2bcfff0a91c8360f678cc00c66049ff572d8a` |
| `Cargo.lock` | `cloud-sdk-sanitization` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` | `1ba6d596f9278b24b5a53683fccb179d5bb457d3f71fc4439fbc9804dbf9b06e` |
| `Cargo.lock` | `cloud-sdk-scaleway` | `-` | `2c796d489c2e44760a74ff8d08ee47f8871cbe482b912e7ce418becd10c55507` |
| `Cargo.lock` | `cloud-sdk-testkit` | `4bbcb31a2bf6d0ac407cd25db1fe3454bbbd8d3d0d03f352fbababb00b635448` | `a8c42496d4d86538fd93cc19e36d702ec67733f9c25cdf2f632870e0c50b4573` |
| `Cargo.lock` | `cmov` | `-` | `7f0fb59ab85e4954ac6eb0c65a3b8bb9124564cb853c99eeb5218b165a896f2e` |
| `Cargo.lock` | `ctutils` | `-` | `a3e1887c858e2982c670636300b85b23477c7d3eb1f222993cb73f707f8a6e25` |
| `Cargo.lock` | `digest` | `c59c590efc1a9b0cc1ea40018560d1b7c38f94cfe8c41228a217ef47b61117da` | `c3645de93ab69b26f17a634fdf09b6a655aee39379a32eb02728ae902fa8e5ce` |
| `Cargo.lock` | `displaydoc` | `cd14c2070244619a68f1c4eb48350adedab72589df99c15dffd81378bb241f25` | `0b6cf482d6f1898827c40bad23de98ecd5b4dc3176830b61209eb2714afc9c54` |
| `Cargo.lock` | `hmac` | `-` | `7298628d34e7a552fe324acf6f6acfc9ca617d4b889abb5f839b3ccdc7140c6c` |
| `Cargo.lock` | `hyper-util` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` | `a6c1d92f247e9c278783c2d423a6e7a74d92470f50fb655b7def4c4c7da245f1` |
| `Cargo.lock` | `jni-macros` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` | `ec028b22a4d2fc8e5d5fc78a199f1723f892418950cae23bd3d45bb53f50139a` |
| `Cargo.lock` | `ovhcloud-v2-probe` | `3f8f5cb0c1b2e86520f0638935ca1721153fdf9fb83959e9ef269cf1e5800732` | `530a189230af86340a43338bee1d7b4ed1b0df975806a313716bdb14aa3761ab` |
| `Cargo.lock` | `pacn` | `-` | `f0754ed727573f217796f5a6d2cb6b7795a82f5e0030467906535ae62ace9f67` |
| `Cargo.lock` | `prost` | `-` | `18d90dbe08c8512d7da8a1b0188857e2c10a129ead75a7c6a23bbff958941cbe` |
| `Cargo.lock` | `reqwest` | `35aaa5f354772a76f6eb7085aea9975acbf92944a53b05d5c8eab96d2c6a3a7f` | `8a9322daf549b13aa2e4d39cd11777168f17e779fa34648c66b6b20b628d7b12` |
| `Cargo.lock` | `serde_derive` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` | `d7c0f5a79fb1c7ed85ba845af1c4c6f3deb3fef6083866970d63c91a335329da` |
| `Cargo.lock` | `syn` | `4a86a564e6edafd6c64afca414b283fac627e6b083a846ce9ae6e54480e87277` | `941be512c7ccf278099ad6dc93ac83544a677bb24e04895e0420af73f7276c8f` |
| `Cargo.lock` | `synstructure` | `2161dd5ceb4db724844f0d84c3e93b40a4ef62089c3a5c1d35c86dfd9e2cfa74` | `5106d1b3ee59e9a676f27ce19a3c6f29fed5e10a65c9562a6bbdf2f60370df90` |
| `Cargo.lock` | `thiserror-impl` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` | `24509bb0289a04421a7cd9982485c4d29b5bf7b01217c045e19559cb216ee7f0` |
| `Cargo.lock` | `tokio` | `012929427cb24f6da2c2ecb9aeb13ae2ddbf38950bec4fcf638fb268ef2a3f5d` | `03d37b96a6b981ef48dad0ee46346b5e1c89baa0e6e38898db2ccd99e7b64899` |
| `Cargo.lock` | `tower-http` | `6733d27df7d93500473d099b1809340be7d1465efe3211318ba1e0c0b0bf3474` | `d5312e6a963550f2b13fbbe801ca3b13be861efbdb5ee418f55cf6407c18ffe6` |
| `Cargo.lock` | `wasm-bindgen-macro-support` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` | `42b3885c7cb896e8a7a400da8802b43cfa11c730bd113e0426b2caa708e280e1` |
| `Cargo.lock` | `xmlparser` | `-` | `5cff5d26e8f35a396ba47cc345d819f6b91be8ca7b3a53d41245a53c4840538b` |
| `Cargo.lock` | `yoke-derive` | `8ff8c99b518cf3fc0a1c6f92584b9304d58511b8343267e6343dfd0a7a8530ed` | `55bec05e4ba3d086a865b51947d50e3ad30c0bfc938f7103260d96f66f3002f7` |
| `Cargo.lock` | `zerofrom-derive` | `0d1e826a7da730a4b9fc4622b73845d4844235e75bcdde4645b1d13cd60c3f3c` | `10e91c4cddb1ae08eaf192d7554d30aabad77fe68b3ebf28a7a6de1379c4458f` |
| `Cargo.lock` | `zerovec-derive` | `a406f12b48b6c1b371cf53362935a62ace1a9b1b04efbc894526fefb38c20057` | `865f8be6d0aa3225d00a31ce33563911d3d5f0ee8acf1f9d4414d4d2b3014b54` |
| `fuzz/Cargo.lock` | `block-buffer` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` | `bae5f3b438d1eda29212de07c5f84901d4f2cea98e17bec46897bde10651803d` |
| `fuzz/Cargo.lock` | `cloud-sdk` | `c3ffc01965d32acb6f0b97d3b3dfdb283a9f9030ec3d7b8727e4c5d51c188380` | `dca1e0e0d257def206cb4d6058e35c703289ebcada33acf6547965d54f707b67` |
| `fuzz/Cargo.lock` | `cloud-sdk-cratesio` | `0f972d4146fe5fd514fbd9fc08158bba6b0af8057ffc48ba1ab2da7d41bc2523` | `3811255c7666c693caca3cb9151f0bd29d787ce503aa5cca310ede536c894ef3` |
| `fuzz/Cargo.lock` | `cloud-sdk-fuzz` | `31e6aca85a9aa36388f20cf7fc4d6daa172a8c533a397ff2cba52d816c947f07` | `1935c696f5154579e32b2d714ad5a6228880275b01b0ee5340ba638f360f08fa` |
| `fuzz/Cargo.lock` | `cloud-sdk-hetzner` | `3776de716037639fe4c95aa687f25fde2436bb53bdf03b3a6f2cac9c606bdaa3` | `a8ccb5628efe7ec1c5d93dde6fdf51b7682c9a1cb550f466cf9fd7ca467c1ba1` |
| `fuzz/Cargo.lock` | `cloud-sdk-reqwest` | `ef111615cc9dc7a953b737e8116bd5dc13b685a017ef3112386c24a6253f4e01` | `6affef3562a547e63f6b4174b0811bd26d869296651a64be3811aafbbad8ae00` |
| `fuzz/Cargo.lock` | `cloud-sdk-sanitization` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` | `1ba6d596f9278b24b5a53683fccb179d5bb457d3f71fc4439fbc9804dbf9b06e` |
| `fuzz/Cargo.lock` | `cloud-sdk-scaleway` | `-` | `14ca36410778cacc43fbf38199dda10fc8eab746b85fa27329954ce27b8558d2` |
| `fuzz/Cargo.lock` | `cloud-sdk-testkit` | `-` | `a8c42496d4d86538fd93cc19e36d702ec67733f9c25cdf2f632870e0c50b4573` |
| `fuzz/Cargo.lock` | `cmov` | `-` | `7f0fb59ab85e4954ac6eb0c65a3b8bb9124564cb853c99eeb5218b165a896f2e` |
| `fuzz/Cargo.lock` | `ctutils` | `-` | `a3e1887c858e2982c670636300b85b23477c7d3eb1f222993cb73f707f8a6e25` |
| `fuzz/Cargo.lock` | `digest` | `c59c590efc1a9b0cc1ea40018560d1b7c38f94cfe8c41228a217ef47b61117da` | `c3645de93ab69b26f17a634fdf09b6a655aee39379a32eb02728ae902fa8e5ce` |
| `fuzz/Cargo.lock` | `displaydoc` | `cd14c2070244619a68f1c4eb48350adedab72589df99c15dffd81378bb241f25` | `0b6cf482d6f1898827c40bad23de98ecd5b4dc3176830b61209eb2714afc9c54` |
| `fuzz/Cargo.lock` | `hmac` | `-` | `7298628d34e7a552fe324acf6f6acfc9ca617d4b889abb5f839b3ccdc7140c6c` |
| `fuzz/Cargo.lock` | `hyper-util` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` | `a6c1d92f247e9c278783c2d423a6e7a74d92470f50fb655b7def4c4c7da245f1` |
| `fuzz/Cargo.lock` | `jni-macros` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` | `ec028b22a4d2fc8e5d5fc78a199f1723f892418950cae23bd3d45bb53f50139a` |
| `fuzz/Cargo.lock` | `pacn` | `-` | `f0754ed727573f217796f5a6d2cb6b7795a82f5e0030467906535ae62ace9f67` |
| `fuzz/Cargo.lock` | `prost` | `-` | `18d90dbe08c8512d7da8a1b0188857e2c10a129ead75a7c6a23bbff958941cbe` |
| `fuzz/Cargo.lock` | `reqwest` | `35aaa5f354772a76f6eb7085aea9975acbf92944a53b05d5c8eab96d2c6a3a7f` | `8a9322daf549b13aa2e4d39cd11777168f17e779fa34648c66b6b20b628d7b12` |
| `fuzz/Cargo.lock` | `serde_derive` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` | `d7c0f5a79fb1c7ed85ba845af1c4c6f3deb3fef6083866970d63c91a335329da` |
| `fuzz/Cargo.lock` | `syn` | `4a86a564e6edafd6c64afca414b283fac627e6b083a846ce9ae6e54480e87277` | `941be512c7ccf278099ad6dc93ac83544a677bb24e04895e0420af73f7276c8f` |
| `fuzz/Cargo.lock` | `synstructure` | `2161dd5ceb4db724844f0d84c3e93b40a4ef62089c3a5c1d35c86dfd9e2cfa74` | `5106d1b3ee59e9a676f27ce19a3c6f29fed5e10a65c9562a6bbdf2f60370df90` |
| `fuzz/Cargo.lock` | `thiserror-impl` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` | `24509bb0289a04421a7cd9982485c4d29b5bf7b01217c045e19559cb216ee7f0` |
| `fuzz/Cargo.lock` | `tokio` | `012929427cb24f6da2c2ecb9aeb13ae2ddbf38950bec4fcf638fb268ef2a3f5d` | `03d37b96a6b981ef48dad0ee46346b5e1c89baa0e6e38898db2ccd99e7b64899` |
| `fuzz/Cargo.lock` | `tower-http` | `6733d27df7d93500473d099b1809340be7d1465efe3211318ba1e0c0b0bf3474` | `d5312e6a963550f2b13fbbe801ca3b13be861efbdb5ee418f55cf6407c18ffe6` |
| `fuzz/Cargo.lock` | `wasm-bindgen-macro-support` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` | `42b3885c7cb896e8a7a400da8802b43cfa11c730bd113e0426b2caa708e280e1` |
| `fuzz/Cargo.lock` | `xmlparser` | `-` | `5cff5d26e8f35a396ba47cc345d819f6b91be8ca7b3a53d41245a53c4840538b` |
| `fuzz/Cargo.lock` | `yoke-derive` | `8ff8c99b518cf3fc0a1c6f92584b9304d58511b8343267e6343dfd0a7a8530ed` | `55bec05e4ba3d086a865b51947d50e3ad30c0bfc938f7103260d96f66f3002f7` |
| `fuzz/Cargo.lock` | `zerofrom-derive` | `0d1e826a7da730a4b9fc4622b73845d4844235e75bcdde4645b1d13cd60c3f3c` | `10e91c4cddb1ae08eaf192d7554d30aabad77fe68b3ebf28a7a6de1379c4458f` |
| `fuzz/Cargo.lock` | `zerovec-derive` | `a406f12b48b6c1b371cf53362935a62ace1a9b1b04efbc894526fefb38c20057` | `865f8be6d0aa3225d00a31ce33563911d3d5f0ee8acf1f9d4414d4d2b3014b54` |
| `tests/reqwest-feature-unification/Cargo.lock` | `async-trait` | `9cd6f3adc55b731ef5c10db95a29f69cffa8773b921d13a438795fae8c55d3dd` | `bd6e97a94f4fbb513ad918086dc735c978b7d5cbc797b213416273c4be243310` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk` | `c3ffc01965d32acb6f0b97d3b3dfdb283a9f9030ec3d7b8727e4c5d51c188380` | `dca1e0e0d257def206cb4d6058e35c703289ebcada33acf6547965d54f707b67` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk-reqwest` | `eeb74dbbe23c61a353f351b80ea23e6db8b4b2bca8a97bc23a63a21f245ede6a` | `04534087a835e62c9708dd739c63e0be9eaab3284277f1fb6dd25a4ff068ded2` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk-sanitization` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` | `1ba6d596f9278b24b5a53683fccb179d5bb457d3f71fc4439fbc9804dbf9b06e` |
| `tests/reqwest-feature-unification/Cargo.lock` | `displaydoc` | `cd14c2070244619a68f1c4eb48350adedab72589df99c15dffd81378bb241f25` | `0b6cf482d6f1898827c40bad23de98ecd5b4dc3176830b61209eb2714afc9c54` |
| `tests/reqwest-feature-unification/Cargo.lock` | `futures-macro` | `2d81472dc886d1c8acb36234bfb634b02cccc60c2b5d55f6f8fe0a7ad13a0ea5` | `6b732f774bead1bf9930351eac9baa599b1cb69041cfa61b5364e77fd6d2ae07` |
| `tests/reqwest-feature-unification/Cargo.lock` | `hyper-util` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` | `a6c1d92f247e9c278783c2d423a6e7a74d92470f50fb655b7def4c4c7da245f1` |
| `tests/reqwest-feature-unification/Cargo.lock` | `jni-macros` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` | `ec028b22a4d2fc8e5d5fc78a199f1723f892418950cae23bd3d45bb53f50139a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `reqwest` | `2737f9eb3f9fda7b4769ebcfb4b43fc93960a08e4f778b2bf277168171b90d9e` | `e011266ff6750f6716d045f065f00e4b0a77583a95b07b7e142bc45dd0bd732d` |
| `tests/reqwest-feature-unification/Cargo.lock` | `serde_derive` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` | `d7c0f5a79fb1c7ed85ba845af1c4c6f3deb3fef6083866970d63c91a335329da` |
| `tests/reqwest-feature-unification/Cargo.lock` | `syn` | `4a86a564e6edafd6c64afca414b283fac627e6b083a846ce9ae6e54480e87277` | `941be512c7ccf278099ad6dc93ac83544a677bb24e04895e0420af73f7276c8f` |
| `tests/reqwest-feature-unification/Cargo.lock` | `synstructure` | `2161dd5ceb4db724844f0d84c3e93b40a4ef62089c3a5c1d35c86dfd9e2cfa74` | `5106d1b3ee59e9a676f27ce19a3c6f29fed5e10a65c9562a6bbdf2f60370df90` |
| `tests/reqwest-feature-unification/Cargo.lock` | `thiserror-impl` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` | `24509bb0289a04421a7cd9982485c4d29b5bf7b01217c045e19559cb216ee7f0` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tokio` | `32f04ae3b984ca6da44652554ea08534d9fab4da8e57462f6b95536348e392f4` | `b68698a10182217ed581ba4ae961d39ce1b179c9b8432d4688859900b45b078d` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tokio-macros` | `a5dd487adf70b1190ff772595f943ca7d6de405d1552aa790379a90e6983ee5e` | `693509eab078004473faad20cc1762f20fc9f8ca8090d52ef415f23e93d6b61b` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tower-http` | `6733d27df7d93500473d099b1809340be7d1465efe3211318ba1e0c0b0bf3474` | `d5312e6a963550f2b13fbbe801ca3b13be861efbdb5ee418f55cf6407c18ffe6` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen-macro-support` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` | `42b3885c7cb896e8a7a400da8802b43cfa11c730bd113e0426b2caa708e280e1` |
| `tests/reqwest-feature-unification/Cargo.lock` | `yoke-derive` | `8ff8c99b518cf3fc0a1c6f92584b9304d58511b8343267e6343dfd0a7a8530ed` | `55bec05e4ba3d086a865b51947d50e3ad30c0bfc938f7103260d96f66f3002f7` |
| `tests/reqwest-feature-unification/Cargo.lock` | `zerofrom-derive` | `0d1e826a7da730a4b9fc4622b73845d4844235e75bcdde4645b1d13cd60c3f3c` | `10e91c4cddb1ae08eaf192d7554d30aabad77fe68b3ebf28a7a6de1379c4458f` |
| `tests/reqwest-feature-unification/Cargo.lock` | `zerovec-derive` | `a406f12b48b6c1b371cf53362935a62ace1a9b1b04efbc894526fefb38c20057` | `865f8be6d0aa3225d00a31ce33563911d3d5f0ee8acf1f9d4414d4d2b3014b54` |
| `tools/prepared-coverage-check/Cargo.lock` | `cloud-sdk-prepared-coverage-check` | `7f8e0e55c47f30ac3f7d9a7cf2d753e04c62239a97ead769cb6286b1f93fba40` | `d50d8671f1bc1c5df0a2d433c6bbfbf635e75dfb67324ec02539dfa81e0715c3` |
| `tools/prepared-coverage-check/Cargo.lock` | `regex-automata` | `-` | `14ee55e6d1ceff6cf3aead85996495dde5b955093259c428953213c5e4755b46` |
| `tools/prepared-coverage-check/Cargo.lock` | `regex-syntax` | `-` | `92b673328c1ab928f9d8ba7d4b4a8be2b309ad925dd57f547503fdf758c9441b` |
| `tools/prepared-coverage-check/Cargo.lock` | `saphyr` | `55aee340a820d26b6cf84d0bb538b831e7f804f2642fe12541e1420b27d43a37` | `63bd800083e6311d8bc6d8b9a76eb2520cd3d300d8a0455d2606c3270ae4c6ce` |
| `tools/prepared-coverage-check/Cargo.lock` | `saphyr-parser` | `0d7bb0be09e63f75e1c236db239e7d12d8416f8ca5f9980f0e8df6219bbc427b` | `b75808f297d259a6ec9b492be1b8432c2c4b51867fe3ec577db4af9dba738d2a` |
| `tools/prepared-coverage-check/Cargo.lock` | `syn` | `ad912ec2b1758d964302af5e3ee2912e664e753aed72a6c29426839666080e6d` | `f576db81afb3d791f067fdc0f6a275d2e05a57448301794557ca5a51f50053fd` |
