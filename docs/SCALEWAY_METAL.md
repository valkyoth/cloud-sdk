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


## Network control

Use the same `MetalReview`, with `MetalChange::Network` for changes. Bind
the exact server and IP/network path identifiers in URL order. These
operations require project scope except for `ListFlexibleIPs`, which
also admits organization-only scope with an explicit `organization_id`.
Project-scoped lists require `project_id`. Use one-based pages of up to
100 and verify any relationship the response cannot prove. For instance, a
Private Network interface does not have a zone field and the physical IP
reply does not normally echo its server. The URL and independent review
must agree before dispatch.

- `baremetal::v1::api::UpdateIP` patches a physical IP's reverse DNS.
  `Reverse` binds the exact nonempty ASCII DNS name with at least two
  labels; one final root dot is allowed. No IP literals, wildcards, empty
  labels or null updates. A pending result does not prove DNS propagation.
- Both [Private Network v1](https://www.scaleway.com/en/developers/api/elastic-metal/private-network/v1/schema.yml)
  and [v3](https://www.scaleway.com/en/developers/api/elastic-metal/private-network/v3/schema.yml)
  expose `ListServerPrivateNetworks`, `AddServerPrivateNetwork`,
  `SetServerPrivateNetworks` and `DeleteServerPrivateNetwork`. Use
  `baremetal::v1::private_network` only in `fr-par-2` (the v1 path enum).
  The `baremetal::v3::private_network` interface admits the six core zones.
  Use the versioned schema paths even where the v3 quickstart shows v1.
  There is no implicit fallback or version conversion.
- Independently verify the full current membership before `Add`, `Remove`
  or destructive `Replace`. Check the Private Network option, IPAM ownership,
  IP availability, routing and effects on live traffic. The server limit
  is eight networks. v1 uses a list of IDs. v3 replacement maps UUIDs to
  IPAM ID arrays; an empty array selects the next free address. Null map
  values have no defined selection semantics and are rejected. An empty
  replacement of existing interfaces disconnects **all** of them. The
  local IPAM limits are 64 IDs per interface and 512 per response page.
  Verify the returned VLAN before configuring any machine.

```rust
use cloud_sdk_scaleway::control::{
    Intent, baremetal::v3::private_network::AddServerPrivateNetwork as Add,
    metal::{MetalChange, MetalInterface, MetalNetwork, MetalReview},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let account = AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?);
let server = "33333333-3333-4333-8333-333333333333";
let network = "44444444-4444-4444-8444-444444444444";
let ips = ["55555555-5555-4555-8555-555555555555"];
let path = [server];
let review = MetalReview::for_operation::<Add>(account, Zone::FrPar1, &path)
    .change(MetalChange::Network(MetalNetwork::Add {
        current: &[],
        interface: MetalInterface { network, ips: &ips },
    }));
let request = Add::request(server, network)?.with(Add::IPAM_IP_IDS, &ips)?;
let intent = Intent::default().metal(&review);
# let _ = (request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

## Flexible IPs

The [v1alpha1 control schema](https://www.scaleway.com/en/developers/api/elastic-metal-flexible-ip/v1alpha1/schema.yml)
is exposed in `control::flexible_ip::v1alpha1::api` for the six core
zones. These are Elastic Metal addresses, not Instance or Load Balancer
resources. The alpha segment is part of the exact route. For networking
operations, deletions return empty HTTP 204 and all other successes
return HTTP 200 JSON. No automatic retries, transfers or DNS lookups.

| Operations | Required independent review |
| --- | --- |
| ListFlexibleIPs, GetFlexibleIP | `Observe`. Inventory filters include any matching tag, status and server ID. Reconcile all pages before asserting membership. |
| CreateFlexibleIP | `Allocate` plus a billable decision. Check remaining quota, IPv4 address or IPv6 block, optional reverse name and any immediate attachment. |
| UpdateFlexibleIP | `Edit`. Send at least one of description, tags or reverse. Omit unchanged fields, never infer clearing from null. |
| AttachFlexibleIP, DetachFlexibleIP | `Attach` or destructive `Detach` for a complete group; `Split` explicitly detaches one member and loses its virtual MAC. |
| GenerateMACAddr, DuplicateMACAddr | `Generate` only for an unused slot with `kvm`, `vmware` or `xen`. `Duplicate` requires different IPs attached to the same server; the destination is in the URL. |
| MoveMACAddr, DeleteMACAddr | Destructive `Move` has the source in the URL and vacant destination in the body. `DeleteMac` removes the chosen IP's MAC after group review. |
| DeleteFlexibleIP | `Release` and destructive approval. Requires a ready, detached IP without a MAC. Irreversible. Detaching alone does not release the address or end charges. |

Supply the exact server's current occupancy to `MetalTarget`. The maximum
is 64 IPs per server. Verify same-zone placement and available capacity,
including in-flight changes, before allocation or attachment. Obtain
`MetalLease` evidence with `metal_lease` using a fresh observation and
independently trusted IDs. A lease is not a lock or freshness guarantee.
Never assume a group is complete from a single page or a single lease.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, View, flexible_ip::v1alpha1::api::{DetachFlexibleIP, FlexibleIP},
    metal::{MetalChange, MetalNetwork, MetalReview},
};
use cloud_sdk_scaleway::identity::{AccountScope, Zone};

fn review_detach(
    fresh: View<'_, FlexibleIP>, account: AccountScope<'_>,
    zone: Zone, server: &str, ip: &str,
) -> Result<(), ContractError> {
    let group = [fresh.metal_lease(account, zone, ip, Some(server), None)?];
    let ids = [ip];
    let request = DetachFlexibleIP::request(&ids)?;
    let review = MetalReview::for_operation::<DetachFlexibleIP>(account, zone, &[])
        .change(MetalChange::Network(MetalNetwork::Detach { group: &group, from: server }));
    let intent = Intent::default().metal(&review);
    // Inspect the exact plan and obtain separate destructive approval here.
    # let _ = (request, intent);
    Ok(())
}
```

The detach body contains only IP IDs. Before returning a checked response,
the decoder compares any echoed source server and MAC with the reviewed
leases, using just the selected lease for a split. The control response
does not retain the review. Use `response.data()?.check_metal_detach(&group)?`
to repeat this check against an independently supplied detached subset.
An absent parent cannot prove the previous
server. A MAC move returns one flexible IP without specifying which end;
the result must identify one of the two, never another IP. Re-read both
endpoints, including their MACs and servers, before treating a move as
complete. Reconcile partial groups and unknown states without replay.

The flexible IP quickstart uses fictional identifiers, IPv6 `/75` and
`mac_address: null`. Follow the product text (single IPv4 or IPv6 `/64`
network) and pinned object schema. The generated decoder accepts an
omitted MAC but rejects an explicit null for that non-null object.
Such conflicting replies are unresolved, not evidence to retry.
