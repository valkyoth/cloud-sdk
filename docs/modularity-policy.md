# cloud-sdk Modularity Policy

`cloud-sdk` must not become a monolithic source tree.

Rules:

- `cloud-sdk` is provider-neutral and stays small.
- `cloud-sdk-hetzner` is the Hetzner endpoint implementation home.
- Hetzner Cloud resources, DNS resources, security resources, and Storage Box
  resources live in separate modules under the Hetzner provider crate.
- Reusable transport adapters, mock transports, test infrastructure, and
  secret-sanitization helpers belong in provider-neutral boundary crates.
- Provider-specific authentication, models, errors, and fixtures stay in the
  provider crate; do not create transport or testkit crates per provider.
- Keep `lib.rs` as module wiring and public API shape.
- Each Rust, Python and shell source file is limited to 500 lines, including
  generated code, tests, tools, provider probes and fuzz targets. Run
  `scripts/validate-file-lengths.sh` from the repository root.
- A file approaching 300 lines should be reviewed for splitting.
- Adapter crates may depend inward on the stable SDK crate; the SDK crate must
  not depend outward on adapters.
- Each provider should use one primary provider crate unless a future boundary
  has a documented technical reason that cannot be shared.
- Feature flags must not silently enable networking, TLS, filesystem, clocks,
  token storage, or async runtimes.
- Production `std` paths require a reviewed feature boundary. The crates.io
  shared rate gate and optional clients require `std`. Native network access
  requires a separate transport selection: `blocking-rustls`,
  `blocking-rustls-webpki-roots` or `async-rustls` on `cloud-sdk-reqwest`.
- Live integration tests are ignored unless explicitly selected. Hetzner
  uses a dev-only adapter. The crates.io and Scaleway harnesses require the
  provider's optional `blocking-rustls` feature. No test harness or credential
  loader belongs in a library build. The [Scaleway live harness](SCALEWAY_LIVE.md)
  exception for direct `std` imports lists individual test files, not a blanket
  exemption for the provider's test tree.
- FIPS remains outside active manifests and transport source until the Brynja
  admission conditions in `docs/FIPS_DEFERMENT.md` are satisfied.

The local gate is:

```bash
scripts/validate-modularity-policy.sh check
```

## Provider Crate Cardinality

- Each provider has exactly one primary package named `cloud-sdk-{provider}`.
- Provider identifiers use one package-name segment, such as `hetzner`,
  `scaleway`, `digitalocean`, or `ovhcloud`.
- Provider API families, authentication, models, errors, and fixtures use
  modules or narrowly reviewed features inside that provider package.
- Cross-provider capabilities use one neutral package named for the capability,
  such as `cloud-sdk-reqwest`, `cloud-sdk-testkit`, or
  `cloud-sdk-sanitization`.
- Nested package names such as `cloud-sdk-ovhcloud-dns`,
  `cloud-sdk-scaleway-reqwest`, or `cloud-sdk-hetzner-testkit` are prohibited.

`scripts/release_crates.py` rejects nested `cloud-sdk` package names in its
publish order, release plan, Cargo workspace metadata, and final publish call.
An exception requires a documented architectural constraint, an explicit
policy and validator change, release notes, and a new pentest-reviewed commit.
