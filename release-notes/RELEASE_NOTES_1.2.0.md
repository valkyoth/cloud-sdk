# cloud-sdk 1.2.0

Security-Review: PASS
Pentest: PASS
Publication: PENDING

Version 1.2.0 adds Scaleway alongside Hetzner and crates.io. All seven
packages move to 1.2.0 from the v1.1.4 workspace baseline. The
[independent review and retest](../security/pentest/v1.2.0.md) passed on
the implementation recorded as `5370b7b0`. GitHub checks, tagging and
publication are separate steps.

To use the blocking Scaleway control client:

```sh
cargo add cloud-sdk-scaleway --features control,blocking-rustls
cargo add cloud-sdk --no-default-features
```

## Scaleway

The new [cloud-sdk-scaleway](../crates/cloud-sdk-scaleway/README.md)
provider covers the [reviewed December inventory](../docs/SCALEWAY_SERVICES.md).
It keeps default builds transport-free and `no_std`. Enable `control` and a
transport for typed control requests, or choose individual protocol features.

- 1,591 control operations, from account, IAM and billing through compute,
  networking, storage, databases, serverless, messaging, observability and AI.
  An operation's API version, experimental status and deprecation are separate.
- The [December 29 refresh](../docs/SCALEWAY_SOURCE_INVENTORY.md#december-29-source-refresh)
  includes the Instance CD-ROM option, Load Balancer IPAM and private-network
  references, Account signature references and the Audit Trail signature filter.
  These changed fields, not the number of operations.
- The [December 30 refresh](../docs/SCALEWAY_SOURCE_INVENTORY.md#december-30-source-refresh)
  adds Audit Trail account-folder events and updates the Cockpit exporter
  SRN format. The exporter still requires an independently approved data
  source. This source refresh followed the independent review.
- 171 additional contracts: 57 Object Storage, 27 messaging, nine registry,
  64 Cockpit and 14 generative APIs including three streaming variants.
  These are Scaleway's supported subsets, not the complete upstream APIs.
- The [client guide](../docs/SCALEWAY_CLIENT.md) covers typed discovery,
  bounded pages, polling and one-shot approval. See
  [network and compute reports](../docs/SCALEWAY_RECIPES.md) and
  [function archives](../docs/SCALEWAY_FUNCTION_ARCHIVES.md) for handoffs.
  Transferring an archive does not deploy it.
- Explicit authority is required for spending, destructive changes and
  sensitive reads. Returned URLs and secret values are not new instructions.
  Never assume a timeout, transport failure or cancellation means a write
  was not applied. Reconcile before issuing a new request.
- [Instance firewall confirmations](../docs/SCALEWAY_COMPUTE.md) compare
  networks rather than IPv6 spelling. A normalized wildcard can stand for
  an omitted filter, but not a different requested network.
- [Object Storage](../docs/SCALEWAY_STORAGE.md) distinguishes confirmed
  non-delivery (`NotSent`) from an uncertain outcome (`DeliveryUnknown`)
  for buffered calls and uploads. Neither triggers an automatic retry.

All 1,762 contracts have blocking, Send-async and local-async fixture
coverage. This is not a claim that every service was live tested. See the
[live evidence](../docs/SCALEWAY_LIVE.md) for the exact limit. Among the
control operations, 142 customer SDK extensions need explicit experimental
opt-in; 74 unlisted-only operations have no binding. See the
[scope decisions](../docs/SCALEWAY_SOURCE_INVENTORY.md),
[coverage ledger](../docs/SCALEWAY_COVERAGE.md) and
[field audit](../docs/SCALEWAY_PROJECTIONS.md) for restrictions.

The remote SDK includes Instance user data and IAM SCIM configuration and
token management. The [guest-local Instance metadata service](../docs/SCALEWAY_SCOPE_RESEARCH.md#instance-local-metadata-api)
and [identity-provider SCIM synchronization](../docs/SCALEWAY_SCOPE_RESEARCH.md#iam-scim-provisioning)
are tracked separately and are not part of 1.2.0.

## Existing providers

- **Hetzner:** public-image requests retain their type filter alongside
  pagination and sorting. Catalogs reject unsupported sort keys. Exact-size
  target buffers work when the query is empty. Use `ClearAliasIps` to remove
  every server alias on a network; an empty replacement list is rejected.
  The Robot boot value error is now publicly nameable.
- **crates.io:** version records expose the exact crate and version, archive
  length, checksum and yank status. A checksum is metadata, not verification
  of a download. Pagination budgets count the complete path and query.
- **Try it locally:** the [three offline examples](../README.md#try-offline)
  use fixtures and require no account, token or cloud resource.

## Shared packages

The core and optional Rustls adapter support observed response headers,
fixed-origin protected authentication, approved streaming transfers and
event responses. Existing providers keep their separate authentication,
origin and transport contracts. No Scaleway dependency is added to Hetzner
or crates.io. The minimum compiler remains Rust 1.92.0; development uses
Rust 1.101.0. [FIPS remains deferred](../docs/RELEASE_PLAN.md).

The blocking adapter can feed a download into an upload without nesting
runtimes. Raw and prepared uploads hold the last chunk until source EOF and
reject final replies observed before the HTTP client takes that chunk.
Local handoff does not prove remote receipt. HTTP status remains available
on body timeouts after final headers.
The testkit classifies delivery failures and counts write attempts. Bounded
query writers leave prior output intact on insufficient capacity. Prepared
async requests clear response body and header buffers before the first poll.
See the [migration notes](../docs/MIGRATION.md#v120) for stricter validation.

All seven archives include both license texts. The license expression remains
`MIT OR Apache-2.0`. The packaged Hetzner Robot tests now include their
fixtures. CI tests the unpacked crates outside the repository.

See the [qualification record](../docs/SCALEWAY_QUALIFICATION.md),
[package matrix](../docs/CRATE_VERSION_MATRIX.md) and
[dependency review](../docs/SCALEWAY_DEPENDENCIES.md) for release scope.
