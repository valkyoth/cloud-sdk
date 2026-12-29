# Reqwest Transport Dependency Admission

Status: admitted only through `cloud-sdk-reqwest/blocking-rustls`,
`cloud-sdk-reqwest/blocking-rustls-webpki-roots`,
and `cloud-sdk-reqwest/async-rustls`,
with reqwest default features disabled. The internal `fuzzing` feature aliases
`blocking-rustls` only for the isolated fuzz workspace.

Checked: 2026-12-29 for maintenance pins; prior admissions below retain their review dates.

## Decision

| Crate | Version | Role | Default features |
| --- | --- | --- | --- |
| `reqwest` | `0.13.6` | URL and HTTP header types used by the transport | disabled |
| `base64-ng` | `2.1.4` | bounded RFC 4648 Basic authorization encoding | disabled |
| `bytes` | `1.12.2` | sanitized owned async request-body handoff | disabled |
| `http` | `1.6.0` | raw request and response-head representation | disabled |
| `http-body-util` | `0.1.5` | raw body ownership and response-frame access | disabled |
| `hyper` | `1.13.1` | bounded raw HTTP/1 implementation | disabled |
| `hyper-rustls` | `0.27.11` | raw rustls HTTPS connector | disabled |
| `hyper-util` | `0.1.23` | raw client, connector, and Tokio adapters | disabled |
| `tokio` | `1.55.1` | opt-in reqwest and raw executor runtime | disabled |
| `url` | `2.5.9` | authority-preserving endpoint parsing | transitive |
| `rustls` | `0.23.49` | TLS implementation | transitive |
| `rustls-platform-verifier` | `0.7.1` | platform trust-store verification | transitive |
| `webpki-roots` | `1.0.12` | deterministic Mozilla trust-root snapshot | disabled |
| `aws-lc-rs` | `1.20.0` | rustls cryptographic provider | transitive |
| `aws-lc-sys` | `0.48.0` | bundled native AWS-LC implementation | disabled |
| `cloud-sdk-sanitization` | `1.2.0` | mandatory core and adapter-owned secret-buffer cleanup | disabled |
| `sanitization` | `2.2.2` | reviewed volatile cleanup primitive | disabled |

Tokio registry SHA-256: `a24fcb985fb3225094813ef0a31bf46ac93c9cae3c875f0930cf111b55c347ec`.
The 1.55.1 patch (MIT, Rust 1.85, no build script) includes runtime parking,
I/O and synchronization fixes. It does not change the selected features.
`scripts/check_admission_evidence.py` compares the workspace, feature-unification
and fuzz locks to this same archive. The isolated fixture still enables only
`rt` directly on Tokio. The production SDK does not select `parking_lot`.

The exact repository graph is pinned by `Cargo.lock`, checked by `cargo deny`,
and recorded in the generated SBOM. Applications own their downstream
resolution and must retain a reviewed lockfile or vendored source set; a
library lockfile is not published as a consumer constraint. All admitted
licenses satisfy `deny.toml`. The rustls trust-root data requires
`CDLA-Permissive-2.0`, which is explicitly admitted. The ordinary transport
graph now uses one `base64 0.23.1` line after hyper-util 0.1.22 converged
with reqwest; the former duplicate-version exception is removed. The boundary
rejects legacy `windows-sys` `0.52.0` if it becomes reachable in any transport
mode, the feature-unification fixture or the fuzz harness on any target.
An inactive lock entry is not itself a reachable dependency.

Aws-lc-sys introduces the workspace's first native dependency build script. It
invokes a C/CMake toolchain to compile vendored C and assembly cryptographic
code. Cargo authenticates the published crate archive against the checksum
pinned in `Cargo.lock`; this does not remove the trust placed in the crate's
build script, bundled source, compiler, assembler, CMake, linker, or build
host. Release CI and reproducible/offline builders must use pinned, audited
build images and toolchains. Offline preparation must preserve Cargo's
authenticated package checksum rather than copying unauthenticated source
trees. The original v0.24 admission is recorded in
[`DEPENDENCY_REVIEW.md#v0240`](DEPENDENCY_REVIEW.md#v0240). Current native
archive checksums and update evidence are recorded in
[`DEPENDENCY_REVIEW.md#v111`](DEPENDENCY_REVIEW.md#v111).

The [reqwest 0.13.6](https://github.com/seanmonstar/reqwest/releases/tag/v0.13.6)
and [hyper-util 0.1.23](https://docs.rs/crate/hyper-util/0.1.23/source/CHANGELOG.md)
patches require Rust 1.85 and retain their previous licenses and SDK feature
selections. The three affected lockfiles also move to tower-http 0.7.1 (MIT,
Rust 1.65), reusing the existing percent-encoding package. The SDK sends
requests through its own Hyper HTTP/1 engine; reqwest's transitive
follow-redirect middleware does not handle these requests. No new defaults,
redirects, proxy settings or automatic retries are enabled.

The earlier 0.13.5 review used the crate metadata, feature list, API
documentation, and upstream source:

- <https://crates.io/crates/reqwest/0.13.5>
- <https://docs.rs/reqwest/0.13.5/reqwest/>
- <https://github.com/seanmonstar/reqwest/tree/v0.13.5>

The 2026-09-09 patch review accepts reqwest 0.13.5 (MIT OR Apache-2.0,
MSRV 1.85, no build script), including timeout classification and proxy-auth
selection fixes. Its features remain unchanged; the SDK disables proxies.
The transitive Base64 requirement changes from 0.22 to 0.23. Locked
`base64 0.23.1` is MIT OR Apache-2.0, MSRV 1.71, with no build script or
runtime dependencies. Its default-on `simd-unsafe` feature compiles additional
upstream unsafe SIMD code; reqwest's `util::basic_auth` still selects the scalar
`BASE64_STANDARD` engine, not those engines. SDK credential formatting continues
to use `base64-ng` and does not call reqwest's Basic-auth helper. This is an
explicit third-party transport admission, not a relaxation of the first-party
unsafe or default no_std policies. The duplicate exception was removed during
Commit 13 after convergence on one Base64 line. Checksums and the complete
lockfile delta are in the dependency review digest.

The 2026-09-04 freshness review accepted `base64-ng 2.0.3`, `hyper 1.11.1`,
`aws-lc-rs 1.18.1`, and `aws-lc-sys 0.45.0`. All retain default-disabled
graphs and MSRVs below this workspace's Rust 1.92 floor. The Base64 update
preserves the scalar API used by Basic authentication and SSH-key parsing
while tightening high-assurance target gating. The Hyper patch preserves the
HTTP/1 features and dependency boundary used by the raw executor. The AWS-LC
pair adds fail-closed AEAD/cipher/digest contract checks, secret cleanup, and
native-build environment hardening; the SDK still enables no FIPS feature.

## 1.1.1 Maintenance Review

The root-store and verifier updates address RUSTSEC-2026-0381 and
RUSTSEC-2026-0382. The deterministic-root feature now admits webpki-roots
1.0.10; applicable platform graphs also resolve webpki-root-certs 1.0.10 and
rustls-webpki 0.103.16. Platform trust stores remain OS-managed and must be
kept current independently. Certificate verification is not disabled.

The admitted Hyper, Tokio, Rustls and AWS-LC updates preserve the existing
feature selections. Basic authorization continues to use the default-disabled
base64-ng scalar/secret APIs; new optional SIMD adapters are not enabled.
No system AWS-LC or FIPS backend is admitted. Complete package-record hashes
are bound in the maintenance dependency review and refreshed SBOMs.

## Commit 20 Platform Verifier Review

Reviewed 2026-09-26. `rustls-platform-verifier 0.7.1` retains MIT OR Apache-2.0,
MSRV 1.85 and no build script. Its production source diff normalizes a trailing
DNS dot consistently on Windows, Apple and Android and removes an unnecessary
provider Arc clone on other targets. Trust-store selection and verification
policy remain enabled. Upstream tests refresh certificates and add the trailing
dot case. Sources: [release source](https://docs.rs/crate/rustls-platform-verifier/0.7.1/source/)
and [Android helper](https://docs.rs/crate/rustls-platform-verifier-android/0.2.0/source/).
The Android helper moves 0.1.1 to 0.2.0, with no runtime dependencies or build
script; it remains an all-target lock entry, not a newly supported bundled
Android transport. Android continues to require a target-native adapter.
Registry archive SHA-256 values are
`1167586491e2b18b8bfbb293e8180ec17c201c4f076d7cb3070ca964e7598f98`
and `eec689c0bc40ff2458a5977b6619cb718087084a18e02a131c599b62d05e1a5f`.

## Feature Boundary

The crate remains no_std and transport-free by default. Its `std` feature also
does not admit reqwest. `blocking-rustls` enables:

- `std`;
- `base64-ng`;
- `cloud-sdk-sanitization`;
- `reqwest/blocking`;
- `reqwest/rustls`.

The feature also enables the direct HTTP/1 stack used by the credential-free
raw executor: `http`, `http-body-util`, `hyper`, `hyper-rustls`, `hyper-util`,
rustls platform verification, and the required Tokio adapters.

`blocking-rustls-webpki-roots` enables the blocking and sanitization
boundaries with an explicit AWS-LC provider, direct rustls configuration, and
`webpki-roots 1.0.12`. Its client receives only the compiled Mozilla snapshot.
Reqwest still compiles its platform-verifier graph, but that verifier is not
installed into this preconfigured client. Root changes require a dependency
update; host enterprise roots, private PKI, revocation checking, and pinning
are not provided by this mode.

`async-rustls` enables:

- `std`;
- `base64-ng`;
- `bytes`;
- `cloud-sdk-sanitization`;
- `reqwest/rustls`.

The same direct raw stack keeps informational responses and trailers observable
and writes admitted data frames directly into caller storage.

It deliberately does not enable `reqwest/blocking`. The core async contract
and testkit do not depend on Tokio. The concrete async reqwest adapter requires
callers to poll requests from an active Tokio executor; it does not create,
install, or own a runtime.

`fuzzing` enables the blocking graph solely so libFuzzer can invoke the
production post-parse validator and an in-memory Hyper HTTP/1 wire parser. It
adds no dependency outside that reviewed graph and is not intended for
applications.

Reqwest default features are disabled. Native TLS, cookies, JSON, multipart,
SOCKS, retries, referer generation, and response decompression are not
admitted. HTTP/2 and Hickory DNS are also absent from both production feature
graphs. Reqwest's implementation still compiles proxy- and redirect-capable
transitive modules; production builders call `no_proxy()` and select
`Policy::none()`, so proxy discovery/use and redirect execution remain disabled
at runtime. A
separate locked, non-published test fixture deliberately enables both on the
same reqwest instance and builds both adapters to exercise Cargo feature
unification against the runtime overrides. Its local `cloud-sdk-reqwest`
dependency enables the standard, deterministic-root, and async transport
features, proving the runtime hardening survives additive feature unification.

The fixture lockfile is a separate 201-package tooling graph. Release and CI
gates apply the root advisory, license, and source policy to that lockfile,
audit it independently, and generate a dedicated SPDX SBOM. The root
production graph retains `multiple-versions = "deny"`. The fixture does not
apply that ban because enabling Hickory and rustls platform verification
together currently requires `core-foundation` `0.9.4` and `0.10.1` on Apple
targets. This exception is confined to the non-published adversarial fixture;
the production reqwest feature graph excludes Hickory.

## Client Policy

Production builders enforce:

- HTTPS-only endpoints;
- rustls with TLS 1.2 as the minimum protocol version;
- platform trust-store certificate verification;
- no invalid-certificate or invalid-hostname bypass;
- HTTP/1 only, even if another dependency enables reqwest HTTP/2;
- the system resolver, even if another dependency enables reqwest Hickory DNS;
- no redirects and no automatic retries;
- no proxy use or environment proxy discovery;
- no gzip, Brotli, Zstandard, or deflate response decompression;
- explicit nonzero total and connect timeouts, each at most 300 seconds;
- explicit validated user agent and bearer authorization;
- caller-sized bounded response bodies;
- strict all-or-none decimal parsing of exactly one of each of the three
  provider-neutral rate-limit response metadata fields;
- async response accumulation limited to caller capacity, followed by one
  complete-success copy into the caller buffer.

The blocking and async clients are cloneable shared handles. Their token store
uses a short-lived standard-library read/write lock over reference-counted
token snapshots. No lock is held while reqwest performs network I/O or while an
async request is suspended. The SDK provides no queue, semaphore, task set,
retry fan-out, sleep, or background rotation worker; applications select and
enforce their own concurrency bounds. A poisoned lock is recovered while its
guard still protects one structurally complete token `Arc`, so an unwind cannot
permanently disable all cloned clients.

The adapter validates the final scheme, host, and port against the configured
endpoint. Request targets are origin-form, and encoded path separators,
backslashes, dot bytes, controls, non-ASCII bytes, fragments, and malformed
percent escapes are rejected before credentials are attached.

Every built client also implements `BoundTransport` and reports a normalized,
credential-free scheme, host, effective port, and base path. The endpoint is
owned immutably by every clone and cannot be replaced through rotation. This
identity enables provider facades to fail closed on official-host, subdomain,
port, scheme, or base-path mismatches. `cloud-sdk-hetzner` supplies this exact
check for both official v1 endpoint families.

Standard transport roots intentionally follow host policy. A compromised or
attacker-extended host trust store, including an enterprise interception root,
can therefore validate a hostile endpoint. The separately reviewed
`blocking-rustls-webpki-roots` feature avoids host-added roots with a compiled
Mozilla snapshot, but it does not provide revocation checks or certificate or
public-key pinning.

FIPS is not admitted by this active transport boundary. The retired experiment
and future Brynja conditions are documented in
[`FIPS_DEFERMENT.md`](FIPS_DEFERMENT.md).

## Secret Boundary

`BearerToken` copies the complete authorization value into adapter-owned
storage, marks reqwest's header value sensitive, redacts diagnostics, and
volatile-clears its owned bytes on drop through `cloud-sdk-sanitization`.
Mutable-byte and guarded-buffer constructors clear their complete caller-owned
source on success or rejection. Rotation validates and allocates a replacement
before changing shared state, so rejected input leaves the active token intact.
In-flight requests retain reference-counted old-token snapshots; retired
adapter storage drops and clears only after the last snapshot finishes.
Request-body copies and caller response buffers are also cleared on their
owned failure or drop paths. Async response data is accumulated in a
pre-reserved adapter-owned sanitized buffer and copied into the already-cleared
caller buffer only after complete success. Dropping the future during connect,
send, or response reading drops and clears that adapter-owned accumulation.

The adapter cannot clear a caller's original immutable token string,
reqwest/header/TLS copies, operating-system socket buffers, kernel memory,
swap, crash dumps, or remote systems. Callers must generate tokens with an
appropriate CSPRNG, rotate and revoke them operationally, minimize scope, and
prefer the source-clearing constructors when mutable storage is available.

The rustls dependency graph internally contains `zeroize` through rustls,
aws-lc-rs, and rustls-pki-types. Workspace crates neither depend on it directly
nor use it as their cleanup API; all workspace-owned cleanup remains behind
`cloud-sdk-sanitization`. Every first-party manifest is checked to prevent a
direct `zeroize` admission.

## Platform Scope

The core and provider crates remain portable no_std libraries. The optional
adapters require a reqwest/rustls-supported std target, platform trust roots,
networking, threads, and the native build requirements of aws-lc-sys. The async
adapter additionally requires an active Tokio executor supplied by the caller.
Linux, Windows, macOS, BSD, Android, and iOS remain intended targets, but a
platform is not claimed as release-verified until its target check or CI job is
recorded. Aesynx compatibility remains a future no_std integration concern and
does not enable this std adapter.

## Verification

Commit 22 remediation makes the already-transitive `tower-service =0.3.3`
(MIT, no default features) an optional direct transport dependency. Its `Service`
trait connects Hyper to a bounded system resolver; no new resolved package is
introduced. Empty/default and std-only graphs remain transport-free. At most
eight raw-adapter DNS jobs may be outstanding across clients/runtimes. Each job
owns its permit until the blocking OS call finishes, even after cancellation.
Saturation fails closed without spawning another job. Private blocking runtime
shutdown detaches on every exit/unwind rather than waiting for DNS; stalled OS
jobs cannot be forcibly cancelled and may occupy the finite budget indefinitely.
This budget does not govern unrelated resolvers used by the application.

`scripts/check_reqwest_boundary.sh`,
`scripts/check_reqwest_webpki_roots_boundary.sh`, and
`scripts/check_fips_deferred.py` verify the exact top-level versions,
default and std graph isolation, separate blocking/async required and forbidden
reqwest features,
absence of native TLS and decompression dependencies, direct-zeroize
exclusion, hardened builder policy, adversarial HTTP/2/Hickory feature
unification, focused tests, fixture lockfile policy and audit coverage,
package verification, and absence of the retired FIPS graph and API.
Every entry point that can compile AWS-LC also sources the shared bundled-build
policy, which rejects target-qualified system-library overrides and forces the
ordinary generic system control off.
The release gate additionally runs the full workspace checks, MSRV
matrix, cargo-deny, cargo-audit, upstream API drift checks, and pentest evidence
validation.
