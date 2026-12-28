# cloud-sdk 1.2.0

Security-Review: PENDING
Pentest: PENDING
Publication: PENDING

Unpublished review candidate. Based on v1.1.4, all seven packages target
1.2.0. Nothing is selected for upload while the release plan is in candidate
mode. Independent review, GitHub checks and explicit release approval remain
required.

## Scaleway

The new [cloud-sdk-scaleway](../crates/cloud-sdk-scaleway/README.md)
provider covers the [reviewed December inventory](../docs/SCALEWAY_SERVICES.md).
It keeps default builds transport-free and `no_std`. Enable `control` and a
transport for typed control requests, or choose individual protocol features.

- 1,591 control operations, from account, IAM and billing through compute,
  networking, storage, databases, serverless, messaging, observability and AI.
  An operation's API version, experimental status and deprecation are separate.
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

## Shared packages

The core and optional Rustls adapter support observed response headers,
fixed-origin protected authentication, approved streaming transfers and
event responses. Existing providers keep their separate authentication,
origin and transport contracts. No Scaleway dependency is added to Hetzner
or crates.io. The minimum compiler remains Rust 1.92.0; development uses
Rust 1.101.0. [FIPS remains deferred](../docs/RELEASE_PLAN.md).

See the [qualification record](../docs/SCALEWAY_QUALIFICATION.md),
[package matrix](../docs/CRATE_VERSION_MATRIX.md) and
[dependency review](../docs/SCALEWAY_DEPENDENCIES.md) for release scope.
