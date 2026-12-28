# Scaleway Elastic Metal

Enable [typed control](SCALEWAY_CONTROL.md). All requests go to the
protected control API under `api.scaleway.com`, in one explicit zone.
The [core v1 schema](https://www.scaleway.com/en/developers/api/elastic-metal/v1/schema.yml)
and [source ledger](SCALEWAY_COVERAGE.md) admit `fr-par-1`, `fr-par-2`,
`nl-ams-1`, `nl-ams-2`, `pl-waw-2` and `pl-waw-3`. No SDK call here
opens a console, runs an installer locally or follows an observed URL.

## Review and execution

Build a `control::metal::MetalReview::for_operation::<O>` for each request.
Supply an independently verified account, zone and all remaining path
identifiers in URL order. Use `&[]` for collections. The operation includes
the interface and version. `Intent::metal(&review)` replaces the previous
product decision. `Observe` is the default action; protected output still
requires `sensitive()`. Keep IDs, paths, input records and response data
private. Use the existing [control execution](SCALEWAY_CONTROL_EXECUTION.md)
client and exact credential scope, never credentials from output data.

```rust
use cloud_sdk_scaleway::control::{Intent, baremetal::v1::api::ListServers, metal::MetalReview};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let review = MetalReview::for_operation::<ListServers>(
    AccountScope::Project(project), Zone::FrPar1, &[]);
let intent = Intent::default().metal(&review).sensitive();
let request = ListServers::request()?
    .with(ListServers::PROJECT_ID, project.as_str())?
    .with(ListServers::PAGE, 1)?
    .with(ListServers::PAGE_SIZE, 20)?;
# let _ = (request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

Use `read_blocking`, `read_async` or `read_local_async` for ordinary reads.
For changes, prepare and inspect the exact wire plan privately. Independently
check availability, quota, compatibility, remote state and the full cost
including fees and commitment. Supply the correct [decision, budget and
permit](SCALEWAY_WORKFLOWS.md) before `execute_blocking`, `execute_async` or
`execute_local_async`. Product evidence does not confer permissions, prove
remote state or lock the server. A new review is required after changes.

## Core v1

The 30 core operations are in `control::baremetal::v1::api` under
`/baremetal/v1/zones/{zone}`. All JSON successes require HTTP 200.
Only StopBMCAccess and ValidatePartitioningSchema have empty HTTP 204
successes. StopServer sends `{}`; migration sends no body.

| Operations | Checks and effects |
| --- | --- |
| ListOffers, GetOffer, ListOptions, GetOption, ListOS, GetOS | Inventory, exact resource/zone, option type and price shape. Check stock, licensing and OS fields before ordering. |
| GetDefaultPartitioningSchema, ValidatePartitioningSchema | Offer/OS selection; validation is a separately approved POST, not installation. |
| ListServers, GetServer, ListServerEvents, GetServerMetrics | Sensitive reads. Validate filters, identity, bounded metric points and consistent timestamp direction. |
| CreateServer, BatchCreateServers | `Order` binds offer, quantity, options, capacity, protection, commitment and any installation. Both require billable approval. |
| InstallServer, DeleteServer | Fresh `MetalState` and billable destructive approval; do not install on or delete a protected server. Verify backups first. |
| StartServer, RebootServer, StopServer | Review power and exact boot mode. Additional SSH keys only for rescue. Stopping does not release the server or end charges. |
| StartBMCAccess, GetBMCAccess, StopBMCAccess | Explicit console lifecycle, sensitive credentials and checked expiry. |
| UpdateServer, ListSettings, UpdateSetting | Reject ineffective all-null patches. Review protection and user-data changes, explicit cancellation of scheduled deletion and the selected project setting. |
| AddOptionServer, DeleteOptionServer | Review the server and option IDs, fee or removal and any future expiry. |
| MigrateServerToMonthlyOffer, UpdateServerCommitment, UpgradeServerCommitment | Separately approve monthly migration, exact renewal boolean or new commitment period. |

Project-scoped orders and server lists require the project selector;
organization-only orders/lists require the organization selector. A batch
has its own nested owner and zone, checked against the trusted destination.
Individual server actions and settings require project scope. Server events,
metrics and layouts can lack independent ownership echoes. Check all
relationships before dispatch. Lists use [numbered pages](SCALEWAY_PAGINATION.md)
starting at one, up to 100 items; never follow links or retry implicitly.

## Installation and credentials

Review the exact OS, hostname and nonempty set of authorized SSH key UUIDs.
Use caller-owned protected storage, such as `SecretString::try_with_secret`,
and construct and execute borrowing records inside the callback. Inspect
returned SSH IDs or other text only with `Observed::inspect`. Never log the
payload, URLs, passwords or cloud-init bytes. Network boot is an independent
HTTPS URL and persistence decision. Initial cloud-init belongs to the order;
reinstall uses a typed file. The local limit is 256 KiB.

For a custom layout, list each `MetalDisk` in request order with usable
capacity after metadata reservations. Check the [partitioning guide](https://www.scaleway.com/en/docs/elastic-metal/how-to/configure-disk-partitions/).
Local checks cover checked byte addition, monotonically increasing partitions,
a final optional grow-to-fill extent, device references, RAID/ZFS membership
and absolute mount points. Limits are 32 disks, 128 partitions per disk,
256 total. These guards do not prove bootability, device availability or OS
support. Have the provider validate the actual layout before installing.

Console access needs a verified Remote Access option, one hour since
installation and a reviewed source IPv4 address. Call `with_active_console`
with the independently trusted exact HTTPS URL and current UTC timestamp;
expiry is checked at access, not inferred from HTTP success. Generic fields
are protected observations, not proof of freshness. `with_rescue_login`
requires ready rescue mode. Close console access and separately review
removing the paid option when no longer needed.

## Reconciliation

Use `metal_state(MetalGoal::...)` with a bounded `TaskWaiter` and a fresh,
scoped GetServer observation. Install completion checks both the OS and
hostname; verify a new transition independently if reusing the same OS.
Unexpected states cannot imply success. Do not equate server readiness
with completion of an unrelated option change, reboot or deletion.

A batch contains 1 to 100 unique reviewed hostnames. `metal_host` correlates
only explicit installation hostnames, not array order or display names.
An absent or uncorrelated result is unresolved. Use the [batch and delivery
workflow](SCALEWAY_WORKFLOWS.md) to record each outcome. Reconcile missing,
partial, malformed and cancelled results independently. Never resubmit the
whole batch or assume an abandoned order was not delivered.
