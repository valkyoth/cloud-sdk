# Migration Digest

This document consolidates release migrations. Earlier complete snapshots remain available from their signed Git tags and repository history.

Add future release sections here instead of creating another version-named file. Current policies live in the focused documents linked from each release note and in the release roadmap.

## v1.2.0

Existing providers need no Scaleway feature. Upgrade related packages together
when sharing SDK types, especially across adapters and testkit. To opt in, see
the [client guide](SCALEWAY_CLIENT.md); check upstream API version, account,
locality and operation effect rather than inferring them from the package
version.

If you tried Scaleway from a development checkout before its first release:

- Inspect each [queue delivery](SCALEWAY_QUEUES.md) via `delivery.message`.
  The queue-bound `delivery.receipt` remains available on payload errors.
- Bind [SQL creation](SCALEWAY_SQL.md) to the reviewed account, region and
  optional version. Use network addresses, not host addresses, in CIDR rules.
- Custom [Object Storage](SCALEWAY_STORAGE.md) raw executors must classify
  delivery errors. Use the service markers for `registry` and `generative-apis`
  rather than deriving credential scopes from feature names.
- Handle Remote Read's unit variant `Error::Snappy` without inspecting an
  upstream codec error. Check the [AI rate gate](SCALEWAY_GENERATIVE.md)
  separately from a completed reply; it can block the next call without
  invalidating an existing result.

For Hetzner, `ServerActionRequest::ChangeAliasIps` now rejects an empty slice
during preparation as well as construction. To intentionally remove all aliases
from one network, pass `cloud::servers::actions::ClearAliasIps::new(network)`
to the same action. This matches the [CLI clear option](https://github.com/hetznercloud/cli/blob/main/docs/reference/manual/hcloud_server_change-alias-ips.md)
and the [empty array sent by the Go SDK](https://github.com/hetznercloud/hcloud-go/blob/main/hcloud/server.go#L913-L927).

Check the following when upgrading from `1.1.4`:

- **Hetzner:** use a sort key supported by the selected catalog. Do not mix
  conflicting image-type filters. Catalog, server and security IDs now use the
  same maximum as other Cloud resources.
- **crates.io:** budget the complete continuation target, including the path,
  even for query-only links. The `serde` feature still enables `alloc`; users
  importing a serializer must declare it in their own manifest.
- **Shared clients:** totals must agree with page boundaries and continuation
  metadata. An empty numbered page with a continuation now reports
  `EmptyPageWithContinuation` even with a known total; missing entries on a
  final page still report `InvalidEntryCount`.
  Equivalent timestamp spellings with trailing fractional zeros
  now compare equal. With the longest-delay policy, diagnostics identify the
  governing delay source, not simply the presence of two headers.

## v0.27.0

**Topics:** Required Request Inputs; Action Intent; Custom Credential Endpoints; Errors  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.27.0/docs/MIGRATION_0.27.0.md)

## v0.28.0

**Topics:** Transport Receivers; Endpoint Identity; Token Ingestion And Rotation; Testkit  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.28.0/docs/MIGRATION_0.28.0.md)

## v0.29.0

**Topics:** Prepared Operations; Checked Responses; Reqwest Behavior; Testkit Behavior; Unchanged Boundaries  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.29.0/docs/MIGRATION_0.29.0.md)

## v0.30.0

**Topics:** Prepare Provider Requests; Buffer Failure; Firewall Resource Intent; Response Decoding  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.30.0/docs/MIGRATION_0.30.0.md)

## v0.31.0

**Topics:** Prepared Operation Identifiers; Checked Decoding; Allocation Boundary; Sensitive Responses  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.31.0/docs/MIGRATION_0.31.0.md)

## v0.32.0

**Topics:** Dependency Versions; ProviderService Construction; Accessor Renames; Defining Another Provider; Behavior  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.32.0/docs/MIGRATION_0.32.0.md)

## v0.33.0

**Topics:** Dependency Versions; Known Methods; Provider Extension Methods; Exhaustive Matches; Unsupported Protocol Modes  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.33.0/docs/MIGRATION_0.33.0.md)

## v0.34.0

**Topics:** Dependency Versions; ProviderService; Reqwest Endpoint Construction; Hetzner Policy; Canonical Authority Input  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.34.0/docs/MIGRATION_0.34.0.md)

## v0.35.0

**Topics:** Dependency Versions; Structured Targets; Rejected Input; Error Changes  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.35.0/docs/MIGRATION_0.35.0.md)

## v0.36.0

**Topics:** Dependency Versions; Request Headers; Reserved Ownership; Response Headers; Provider And Testkit Changes; Retained Metadata Boundary  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.36.0/docs/MIGRATION_0.36.0.md)

## v0.37.0

**Topics:** Dependency Versions; Transport Implementations; Direct Transport Calls; Prepared Execution; Hetzner Decoding; Cleanup Scope  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.37.0/docs/MIGRATION_0.37.0.md)

## v0.38.0

**Topics:** Dependency Versions; Response Buffers; Operation Metadata; Retaining Request Identifiers; Decoder Workspace; Guarantee Limits  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.38.0/docs/MIGRATION_0.38.0.md)

## v0.39.0

**Topics:** Dependency Versions; Transactional Encoding; Preparation Cleanup; Capacity Profiles; Guarantee Limits  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.39.0/docs/MIGRATION_0.39.0.md)

## v0.40.0

**Topics:** Dependency Versions; Raw Execution; Delivery Failures; Header Ownership; Blocking Runtime  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.40.0/docs/MIGRATION_0.40.0.md)

## v0.41.0

**Topics:** Dependency Versions; Authenticated Client Construction; Rotation And Refresh; Hetzner Migration Boundary  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.41.0/docs/MIGRATION_0.41.0.md)

## v0.42.0

**Topics:** Dependency Versions; Basic Authentication; Canonical Signing Inputs; Robot Boundary  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.42.0/docs/MIGRATION_0.42.0.md)

## v0.43.0

**Topics:** Dependency Versions; Prepared Requests; Authenticated Requests; Reqwest Adapter; Testkit  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.43.0/docs/MIGRATION_0.43.0.md)

## v0.44.0

**Topics:** Dependency Versions; Renamed Numbered Types; Opaque Cursor And Marker State; Provider Links  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.44.0/docs/MIGRATION_0.44.0.md)

## v0.45.0

**Topics:** Dependency Versions; Provider-Owned Decoding; Delay Policy  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.45.0/docs/MIGRATION_0.45.0.md)

## v0.46.0

**Topics:** Dependency Versions; Prepared Body Capability; Retry Migration  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.46.0/docs/MIGRATION_0.46.0.md)

## v0.47.0

**Topics:** Dependency Versions; Send Async Implementations; Local-Only Implementations; Cancellation Migration; Testkit  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.47.0/docs/MIGRATION_0.47.0.md)

## v0.48.0

**Topics:** Dependency Versions; New Streaming Boundary; Policy Migration; Retry Migration  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.48.0/docs/MIGRATION_0.48.0.md)

## v0.49.0

**Topics:** Dependency Versions; New Boundary  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.49.0/docs/MIGRATION_0.49.0.md)

## v0.50.0

**Topics:** Dependency Versions; Additive Typed Route; Operation Identifiers  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.50.0/docs/MIGRATION_0.50.0.md)

## v0.51.0

**Topics:** State-Changing Execution; Authenticated Transport Capability; Typed Hetzner Operations; Transport Errors; Retry Integration; Compatibility  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.51.0/docs/MIGRATION_0.51.0.md)

## v0.52.0

**Topics:** Typed Execution; Send Async Bounds; Cancellation And Cleanup  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.52.0/docs/MIGRATION_0.52.0.md)

## v0.53.0

**Topics:** Action Polling; Pagination; Rust Version  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.53.0/docs/MIGRATION_0.53.0.md)

## v0.54.0

**Topics:** Opt-In Diagnostics; Rust Version  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.54.0/docs/MIGRATION_0.54.0.md)

## v0.55.0

**Topics:** Package Versions; v0.51: Execution Permits; v0.52: Client Kernel; v0.53: Workflow Drivers; v0.54: Diagnostics; v0.55: Dynamic Testkit; Compatibility  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.55.0/docs/MIGRATION_0.55.0.md)

## v0.56.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.56.0/docs/MIGRATION_0.56.0.md)

## v0.57.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.57.0/docs/MIGRATION_0.57.0.md)

## v0.58.0

**Topics:** Core Additions; Reqwest Changes  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.58.0/docs/MIGRATION_0.58.0.md)

## v0.59.0

**Topics:** Header Cursor Pagination; Schema Validation  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.59.0/docs/MIGRATION_0.59.0.md)

## v0.60.0

**Topics:** Public API Additions; OVHcloud Probe Boundary  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.60.0/docs/MIGRATION_0.60.0.md)

## v0.61.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.61.0/docs/MIGRATION_0.61.0.md)

## v0.62.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.62.0/docs/MIGRATION_0.62.0.md)

## v0.63.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.63.0/docs/MIGRATION_0.63.0.md)

## v0.64.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.64.0/docs/MIGRATION_0.64.0.md)

## v0.65.0

**Topics:** DNS Success Variants; TSIG And Future RR Types  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.65.0/docs/MIGRATION_0.65.0.md)

## v0.66.0

**Topics:** Security Success Results; Certificate Accessors  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.66.0/docs/MIGRATION_0.66.0.md)

## v0.67.0

**Topics:** Storage Box Results; Private Fields; Typed Response Identity  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.67.0/docs/MIGRATION_0.67.0.md)

## v0.68.0

**Topics:** Application Code  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.68.0/docs/MIGRATION_0.68.0.md)

## v0.69.0

**Topics:** Existing Applications; Adopting Named Client Storage; Adopting The Hetzner Facade  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.69.0/docs/MIGRATION_0.69.0.md)

## v0.70.0

**Topics:** Existing Applications; Adopting Named Cloud Reads; Adopting Named State Changes; Remaining Service Methods  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.70.0/docs/MIGRATION_0.70.0.md)

## v0.71.0

**Topics:** Adopting Named DNS Reads; Adopting Named DNS State Changes; FIPS Feature Removal  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.71.0/docs/MIGRATION_0.71.0.md)

## v0.72.0

**Topics:** Classifying Provider Request Bodies; Adopting Named Security Reads; Adopting Named Security State Changes; SSH-Key Rotation  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.72.0/docs/MIGRATION_0.72.0.md)

## v0.73.0

**Topics:** Adopting Named Storage Reads; Adopting Named Storage State Changes; Large Response Storage  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.73.0/docs/MIGRATION_0.73.0.md)

## v0.74.0

**Topics:** Published API; Robot Planning Evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.74.0/docs/MIGRATION_0.74.0.md)

## v0.75.0

**Topics:** Robot Form Bodies; Existing Provider Clients; Reqwest FIPS Removal; Not Yet Available  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.75.0/docs/MIGRATION_0.75.0.md)

## v0.76.0

**Topics:** Provider-Neutral Attempt State; Protected Robot Credentials; Published Dependencies  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.76.0/docs/MIGRATION_0.76.0.md)

## v0.77.0

**Topics:** Robot Error Decoding; Published Dependencies  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.77.0/docs/MIGRATION_0.77.0.md)

## v0.78.0

**Topics:** Preparing A Server Read; Model Differences  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.78.0/docs/MIGRATION_0.78.0.md)

## v0.79.0

**Topics:** Preparing A Cancellation Read  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.79.0/docs/MIGRATION_0.79.0.md)

## v0.80.0

**Topics:** Published Versions; Preparing An IP Read  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.80.0/docs/MIGRATION_0.80.0.md)

## v0.81.0

**Topics:** Preparing A Subnet Read  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.81.0/docs/MIGRATION_0.81.0.md)

## v0.82.0

**Topics:** Preparing A Reset Read  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.82.0/docs/MIGRATION_0.82.0.md)

## v0.83.0

**Topics:** Workspace Version; New Failover API; Behavioral Requirements  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.83.0/docs/MIGRATION_0.83.0.md)

## v0.84.0

**Topics:** Workspace Version; New Wake-on-LAN API; Behavioral Requirements  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.84.0/docs/MIGRATION_0.84.0.md)

## v0.85.0

**Topics:** Published Versions; Preparing A Boot Read; Mutation Requirements  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.85.0/docs/MIGRATION_0.85.0.md)

## v0.86.0

**Topics:** Source Versions; Preparing A Reverse-DNS Read; Mutation Requirements  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.86.0/docs/MIGRATION_0.86.0.md)

## v0.87.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.87.0/docs/MIGRATION_0.87.0.md)

## v0.88.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.88.0/docs/MIGRATION_0.88.0.md)

## v0.89.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.89.0/docs/MIGRATION_0.89.0.md)

## v0.90.0

**Topics:** Robot vSwitch Preparation  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.90.0/docs/MIGRATION_0.90.0.md)

## v0.91.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.91.0/docs/MIGRATION_0.91.0.md)

## v0.92.0

**Topics:** release-specific review evidence  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.92.0/docs/MIGRATION_0.92.0.md)

## v0.93.0

**Topics:** Billable Orders; Compatibility  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.93.0/docs/MIGRATION_0.93.0.md)

## v0.94.0

**Topics:** Robot Client; Core Status Errors; Compatibility  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.94.0/docs/MIGRATION_0.94.0.md)

## v0.95.0

The v0.91-v0.95 public checkpoint adds all 89 active Robot operations,
ordering catalogs, 30-day transaction snapshots, cost-authorized orders, and
one-generation authentication lockout. State changes remain permit-gated;
indeterminate dispatch requires reconciliation; shared credentials across
clients/processes require an external coordinator. The separately sealed live
harness executes only typed `GET /server` with private credential files after a
credential-free build. See [v0.91](#v0910) through [v0.94](#v0940) and the
[`LIVE_SMOKE_TESTING.md`](LIVE_SMOKE_TESTING.md) runbook. Default features,
Rust 1.92 MSRV, transport-free `no_std`, and sanitization 0.19 remain unchanged.

## v0.96.0

Use typed `ServerMetricTypes`, `ServerMetricsStep`, and source-locked query
arguments. The removed Primary IP `type` filter has no upstream replacement;
the deprecated `PrimaryIpListRequest::with_type` remains source-compatible but
fails query encoding instead of silently sending an obsolete filter. Use
current `name` or `ip` filters. Image `name` and `label_selector` filters are
available through `SourceLockedQuery`. Preparation rejects operation/query
mismatches.

## v0.97.0

Use `cloud_sdk_hetzner::metadata` only with its fixed `MetadataRoute`,
`MetadataRequest`, and provider-bound `LinkLocalHttpEndpoint`; never attach
credentials or configure another origin. Load Balancer and Primary IP response
decoding now rejects the contradictory cross-field states identified by the
August 2026 changelog while retaining valid additive fields.

## v0.98.0

No supported Rust API changed. Reqwest transport features now compile only on
Linux, Windows, macOS, and FreeBSD. Android, iOS, WASM, and bare-metal users
must use a target-native implementation of the provider-neutral transport
traits; selecting a reqwest transport feature now emits an explicit error.
`cloud-sdk-reqwest/std` no longer enables `cloud-sdk/std` transitively. Enable
both features explicitly when core std integrations are required.

## v0.99.0
No Rust API migration is required; this internal tag changes only release tooling and evidence.
Crates.io remains at 0.95.0; internal source consumers follow the v0.99 version matrix.

## v0.100.0

Update the cumulative public checkpoint together:

```toml
[dependencies]
cloud-sdk = "0.100.0"
cloud-sdk-hetzner = { version = "0.47.0", features = ["serde"] }
cloud-sdk-reqwest = { version = "0.37.0", features = ["blocking-rustls"] }
```

`cloud-sdk-testkit 0.31.1` carries only the core dependency update;
`cloud-sdk-sanitization 0.19.0` is unchanged. Existing named clients remain
source compatible. Adopt `SourceLockedQuery` for operations lacking a narrower
query type, the corrected `ServerMetricsRequest` for metrics, and the fixed
credential-free metadata endpoint/builders for Server Metadata. Reqwest
transport features are supported only on Linux, Windows, macOS, and FreeBSD;
other targets provide their own neutral transport. The manual controlled-
mutation protocol is release tooling, not a runtime API. A workspace-wide
semver comparison against v0.95 verifies that the cumulative public checkpoint
does not remove or incompatibly alter an existing API item.

## v1.0.0

Update all first-party packages together:

```toml
[dependencies]
cloud-sdk = "=1.0.0"
cloud-sdk-hetzner = { version = "=1.0.0", features = ["serde"] }
cloud-sdk-reqwest = { version = "=1.0.0", features = ["blocking-rustls"] }
cloud-sdk-sanitization = "=1.0.0"
cloud-sdk-testkit = "=1.0.0"
```

No source, feature, behavior, platform, or third-party dependency migration is
required from the published v0.100.0 package set. The coordinated version
change establishes the stable SemVer contract. FIPS remains excluded and
deferred until the separately reviewed Brynja integration is ready.

## v1.1.0 Candidate - crates.io Commit 6

No migration is required for existing Hetzner incremental-decoder imports. Neutral consumers may select `cloud-sdk/alloc` and use `cloud_sdk::incremental_json` directly. The implementation and limits are shared. Core's alloc graph now enables protected parser storage, while defaults remain allocation-free. New crates.io APIs are unreleased foundations; the [wire contract](CRATESIO_WIRE_POLICY.md) and Commit 7 [request policy](CRATESIO_REQUEST_POLICY.md) distinguish admission, typed requests, scheduling, and continuation helpers from the operation clients still planned for later commits. No existing caller is forced onto the new types. Commit 8 adds [discovery execution](CRATESIO_DISCOVERY_POLICY.md) and the neutral `BoundUserAgent` inspection contract for raw adapters; existing transport traits remain unchanged. The [Hetzner refresh](SPEC_LOCK.md#reviewed-live-drift-2026-09-10) requires image replay fixtures to carry the current nullable `deprecation` field, enforces source IP-name bounds and tolerates announced legacy `deprecated` omission. Use replacement deprecation metadata rather than the legacy field. Commit 9 adds the [catalog surface](CRATESIO_CATALOG_POLICY.md) without changing existing imports. Choose `cargo_search` for the stable minimal response and `list` for full web records; no existing caller must migrate or enable a transport. Commit 10 adds [version operations](CRATESIO_VERSION_POLICY.md) without changing published APIs. Version lists require explicit PerPage and reject numbered pages; README returns an inert JSON URL rather than HTML. Commit 11 adds DownloadRequest/DownloadClient and ArtifactDownload contracts without changing stable APIs. Consumer installs now use cargo add rather than copy-pasted exact pins; candidate-only APIs require checkout paths. The bundled raw reqwest adapter remains buffered; artifact streaming requires a caller-supplied anonymous adapter and reviewed SHA-256 hook.
