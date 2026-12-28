# Platform Support

Status: stable v1.0 platform and MSRV contract; runtime support remains bounded
by the selected transport and operating environment.

## Scope Of The Claim

`cloud-sdk`, `cloud-sdk-cratesio`, `cloud-sdk-hetzner`, `cloud-sdk-scaleway`,
`cloud-sdk-sanitization`, and `cloud-sdk-testkit` are portable no_std-first
crates. Their default features do not require an allocator, network client,
TLS implementation, async runtime, filesystem, clock, socket API, or
operating-system abstraction crate.

`cloud-sdk-reqwest` is different. Its default feature set is transport-free,
but `blocking-rustls`, `blocking-rustls-webpki-roots`,
and `async-rustls` deliberately enable std, reqwest, rustls, sockets, DNS, and
runtime integration. A portable provider model
compiling for a target does not imply that this optional adapter is supported
on that target.

The crates.io provider's opt-in `blocking-rustls` and `async-rustls` features
select this same neutral native transport boundary. Its independent
`artifact-sha256` feature remains no_std; default, alloc and Serde selections
do not enable an operating-system transport. Enabling every provider feature
is therefore a native build, not a portable-target claim.

The [Scaleway client](SCALEWAY_CLIENT.md) has the same opt-in native
transport boundary. The `control` and protocol features (including S3,
messaging, remote read and generative streams) use `alloc` but no networking
stack. Compile coverage for these features assumes support for the required
atomics and a caller allocator. Real execution also requires a reviewed
transport and the appropriate time, admission, and storage policies.

## Support Terms

- **Native CI**: the complete workspace and every feature compile on a native
  GitHub-hosted runner on every change.
- **Portable CI**: the portable crates compile for the named target with both
  default no_std features and their alloc/Serde feature combination.
- **Best effort**: the architecture is compatible with the crate design, but
  no native runtime or transport job is part of the release gate.
- **Unsupported transport**: no `cloud-sdk-reqwest` compatibility claim is
  made. Use a target-native implementation of the core transport traits.

Compile evidence is not a promise that a provider endpoint is reachable from a
specific device, application sandbox, network policy, or TLS trust store.

## Target Matrix

| Platform | Representative Rust target | Portable crates | Reqwest adapter |
| --- | --- | --- | --- |
| Linux x86-64 | `x86_64-unknown-linux-gnu` | Portable CI | Native CI |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | Portable CI | Best effort |
| Windows x86-64 | `x86_64-pc-windows-msvc` | Portable CI | Native CI |
| FreeBSD x86-64 | `x86_64-unknown-freebsd` | Portable CI | Best effort |
| macOS x86-64 | `x86_64-apple-darwin` | Portable CI | Native CI on `macos-15-intel` |
| macOS ARM64 | `aarch64-apple-darwin` | Portable CI | Native CI on `macos-15` |
| Android ARM64 | `aarch64-linux-android` | Portable CI | Unsupported transport |
| iOS ARM64 | `aarch64-apple-ios` | Portable CI | Unsupported transport |
| WebAssembly | `wasm32-unknown-unknown` | Portable CI | Unsupported transport |
| Cortex-M4F class | `thumbv7em-none-eabihf` | Portable CI | Unsupported transport |

Other BSDs, Linux architectures, Windows architectures, Apple targets, and
embedded triples are best effort until added to the explicit allowlist and CI
matrix. Aesynx is not yet a Rust target and cannot be compiled here today; its
future integration should implement the provider-neutral transport contracts
without changing default crate dependencies.

### Additional Targets

The [Scaleway candidate checks](SCALEWAY_QUALIFICATION.md#additional-package-checks)
found two bare-metal combinations outside the matrix that **do not qualify**
for the combined optional protocol features. The default build checked
cleanly, but Rust 1.101.0 reported future-incompatibility warnings for:

- `aarch64-unknown-none-softfloat`: `sha2` and `memchr` (via `serde_json`)
  enable NEON on a soft-float target. See [rust-lang/rust#134375](https://github.com/rust-lang/rust/issues/134375).
- `x86_64-unknown-none`: `sha2` enables SIMD features affected by
  [rust-lang/rust#117938](https://github.com/rust-lang/rust/issues/117938).

Do not treat a successful `cargo check` as evidence for deployment on these
targets. Recheck upstream fixes with `--future-incompat-report` and qualify
the exact target and feature set before claiming support.

## Feature Evidence

For every portable target, CI runs these equivalent checks:

```sh
scripts/check_platform_matrix.sh --portable TARGET
```

The command checks:

- all six portable crates with `--no-default-features`;
- `cloud-sdk/alloc`;
- `cloud-sdk-cratesio/alloc` and `cloud-sdk-cratesio/serde` independently;
- `cloud-sdk-sanitization/alloc`;
- `cloud-sdk-hetzner/alloc` and `cloud-sdk-hetzner/serde` independently;
- `cloud-sdk-scaleway/alloc`, `cloud-sdk-scaleway/serde` and the complete
  portable Scaleway control and protocol feature combination separately; and
- `cloud-sdk-testkit/alloc`.

Native Linux, Windows, macOS ARM64, and macOS x86-64 jobs run:

```sh
scripts/check_platform_matrix.sh --native
```

That command checks every portable crate with all features and independently
checks and tests the standard, deterministic-root, and async reqwest/rustls
adapters before testing their combined graph. It also executes the
offline Hetzner live-smoke tests natively, proving Unix credential-file checks
on Linux and macOS and explicit fail-closed behavior on Windows. The complete
workspace runtime suite remains Linux evidence; Windows and both macOS
architectures execute the same feature-specific transport tests.

Unsupported Android, iOS, WASM, and bare-metal transport combinations are
compiled as expected failures. The gate requires the crate-owned diagnostic
and rejects accidental success. See [`NATIVE_BUILD_REVIEW.md`](NATIVE_BUILD_REVIEW.md)
for the complete build-script and target-edge review.

FIPS support is excluded from the 1.0 platform claim and deferred to Brynja.
No active feature, target, or operating environment is claimed as FIPS
validated; see [`FIPS_DEFERMENT.md`](FIPS_DEFERMENT.md).

## Default Dependency Proof

The local and CI check gate runs:

```sh
scripts/check_platform_matrix.sh --default-boundary
```

It inspects the normal default-feature workspace graph for all target-specific
dependency branches. Only the seven SDK packages, the private OVHcloud
probe and the admitted `sanitization` and `subtle` packages are allowed;
every other package fails closed.
Regression tests bind validation to the exact all-target Cargo command and
prove that unknown targets, missing target libraries, extra arguments, and
unlisted dependencies fail closed before a platform claim is accepted.

## Transport Selection

- Linux, Windows, and macOS applications may opt into
  `cloud-sdk-reqwest/blocking-rustls`, `blocking-rustls-webpki-roots`, or
  `async-rustls` subject to their own deployment and trust-store testing. The
  deterministic snapshot mode excludes host private and enterprise roots.
- FreeBSD users may evaluate the reqwest adapter, but this repository does not
  provide a native FreeBSD transport job.
- Android and iOS applications should implement the core blocking or async
  transport contract using a platform-reviewed networking stack. A
  single-threaded adapter may implement `LocalAsyncTransport` without making
  its future `Send`.
- Browser and non-browser WASM environments need a WASM-native local async
  transport; the native reqwest/rustls feature graph is intentionally not
  enabled.
- Bare-metal targets need an allocator-free or caller-buffer transport suited
  to their network stack. Local async execution does not require an allocator
  or executor. The SDK does not select either one.

Target-specific transports must preserve the SDK's bounded response,
credential redaction, timeout, redirect, retry, and cleanup policies. Platform
support does not weaken those security boundaries.
