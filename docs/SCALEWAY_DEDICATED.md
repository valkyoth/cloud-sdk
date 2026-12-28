# Scaleway Dedibox and VPS

Enable `cloud-sdk-scaleway/control`. Use only the [typed control client](SCALEWAY_CONTROL.md)
bound to `api.scaleway.com`, the selected operation, account and locality with
the Scaleway token profile. This is not a Dedibox console login, a legacy
Online.net API, an Instance call or access to a returned console URL. No SDK
executes requests on behalf of this provider. The examples below run offline.

## C39: Inventory

The [Phoenix schema](https://www.scaleway.com/en/developers/api/dedibox/v1/schema.yml)
and the [reviewed SDK-only operations](../provider-drift/scaleway/experimental/review.md)
are distinct. Check eligibility independently, including an existing linked
Dedibox account where required. Bind a separately reviewed, typed request with
`DedicatedReview::for_request` and `Intent::dedicated`. The binding includes
the ledger identity, eligibility family, account, locality, named fields and
ordered array elements. A different product approval replaces it. It is not
proof of IAM, remote state or resource ownership.

```rust
use cloud_sdk_scaleway::control::{
    DedicatedAccess, DedicatedReview, Intent, Operation, dedibox::v1::api::GetServer,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, OrganizationId, ProjectId, Zone};

let account = AccountScope::OrganizationProject {
    organization: OrganizationId::new("22222222-2222-4222-8222-222222222222")?,
    project: ProjectId::new("11111111-1111-4111-8111-111111111111")?,
};
let locality = Locality::Zonal(Zone::FrPar1);
let route = GetServer::route(locality)?;
let expected = GetServer::request(42)?;
let review = DedicatedReview::for_request(DedicatedAccess::Phoenix, account, locality, &expected);
let intent = Intent::default().dedicated(&review).sensitive();
let request = GetServer::request(42)?;
// Bind the trusted transport to route and account before reading with request and intent.
assert_eq!(route.locality(), locality);
assert_eq!(format!("{request:?}"), "Record([redacted])");
# let _ = intent;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Use `read_blocking`, `read_async` (Send), or `read_local_async`. Supply a
trusted organization **and** project, and set `PROJECT_ID` on every read
that exposes that filter. A path-only request cannot transmit an invented
project parameter. Independently confirm the target belongs to that account
before reading, particularly for financial files and server subresources
without parent or account echoes. The SDK rejects conflicting ownership,
zone and ID echoes when modeled. It cannot authenticate an omitted parent.

| `DedicatedAccess` | Module under `control` | Reads and caller checks |
| --- | --- | --- |
| `Phoenix` | `dedibox::v1::api` | 20 zonal reads. Use `fr-par-1`, `fr-par-2` or `nl-ams-1`. Servers, disks, events, recovery, failover, quota, service and offer inventory. |
| `Billing` | `dedibox::v1::billing` | 7 global reads. Financial authority required. `CanOrder` is advisory, never an order permit. |
| `Ipv6` | `dedibox::v1::i_pv6_block` | 4 global reads. `GetIPv6Block` selects the first block; only the available-subnets path takes a block ID. Check quota and delegation. |
| `Rpn` | `dedibox::v1::rpn` | 2 global reads. Verify equipment capability. Select at most one generation for status. |
| `San` | `dedibox::v1::rpn_san` | 4 global reads. Verify private connectivity and SAN entitlement. Distinguish server IP from RPN v2 subnet. |
| `RpnV1` | `dedibox::v1::rpn_v1` | 6 global reads. Distinguish SAN server, server, group and invitation member IDs. |
| `RpnV2` | `dedibox::v1::rpn_v2` | 5 global reads. Group and log identity, membership kind, VLAN and optional v1 compatibility. |
| `Vps` | `vps::v1::vps` | 6 global reads. Separate VPS entitlement. Servers, offers, OS and locations. |

Every family except Phoenix also needs `Intent::experimental()`. These are
[customer SDK contracts](SCALEWAY_SDK_EXPERIMENTAL.md), not published HTTP
guarantees. Phoenix JSON reads require 200. Experimental JSON reads accept
2xx with a checked JSON object, not an empty body or a redirect.

- Use positive `u64` Dedibox IDs, not UUIDs. Response IDs may be numbers
  or canonical decimal strings. The offer's `id` is the product identifier;
  `offer_id` on that response is the original Dedibox ID. For `ListOS`
  supply a compatible server or offer, never both. `GetOS` additionally
  requires `server_id` in the query. Pass separate `SOLD_IN` elements;
  the renderer emits a single CSV value.
- VPS identifiers are opaque, bounded path-safe strings. Use exactly one
  scope on `ListServers`: `PROJECT_ID` with project scope, or
  `ORGANIZATION_ID` with organization-only scope for deliberate wide reads.
  An optional SRN must also pass the shared SRN grammar (UUID leaf), have
  the correct VPS kind and match the opaque ID. An ID alone need not be a UUID.
- Add `.sensitive()` for Phoenix server detail, events, ordered service,
  services, BMC, backup, install and rescue, all billing, SAN detail and IP
  lists, all RPN v1/v2 reads and VPS server list/detail. Treat **all** data
  as private. Never log credentials, console URLs, memberships or files.
  Protect caller copies and clear them promptly. Do not follow a returned
  URL, execute received regexes, or save a supplied filename as a path.
  Invoice and refund downloads are JSON File envelopes with nonempty base64,
  limited to PDF or binary media; neither the name nor type proves file safety.
- Use [bounded pagination](SCALEWAY_PAGINATION.md) for `page`/`page_size`,
  positive pages and at most 100 records. Inspect `response.page()`.
  Unpaged IPv6 and SAN IP lists require a matching total. The shared body cap
  is 8 MiB with a depth-limited JSON decoder. Local limits include 128 disks
  per RAID report, 32 arrays, 64 CPUs, 16 RAID controllers, 128 nested options
  per level and 256 immediate IPv6 children. Oversize or inconsistent results
  fail as a whole; no prefix of a failed response is usable.
- This is a conservative local policy: nested foreign-account resources,
  incomplete identity evidence, noncanonical prefixes or unsupported
  download media can be rejected even on a provider success. Recheck account,
  filters and evidence before retrying. Never infer ownership from a display
  name or from equal integers across products.

The [offline fixtures](../crates/cloud-sdk-scaleway/src/control/api/tests/dedicated.rs)
use independent literal HTTP targets and synthetic payloads in all three modes.

## C40: Changes

Add exactly one `DedicatedChange` with `review.change(...)`. Use a fresh
review for each request. The 26 Phoenix, 25 linked-account and 6 VPS
operations below have **no automatic retries**. All require
[confirmed execution](SCALEWAY_CONTROL_EXECUTION.md) in addition to
product review. Even Phoenix `GetService` is a sensitive PATCH with `{}`,
not the GET `GetOrderedService`.

```rust
use cloud_sdk_scaleway::control::{
    DedicatedAccess, DedicatedChange, DedicatedReview, Intent, Operation,
    dedibox::v1::api::CreateServer,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, OrganizationId, ProjectId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let account = AccountScope::OrganizationProject {
    organization: OrganizationId::new("22222222-2222-4222-8222-222222222222")?,
    project,
};
let approved = CreateServer::request(11, &[], project.as_str())?;
let review = DedicatedReview::for_request(
    DedicatedAccess::Phoenix, account, Locality::Zonal(Zone::FrPar1), &approved,
).change(DedicatedChange::Order { remaining: 1, outstanding: 0 });
let intent = Intent::default().dedicated(&review).sensitive();
let request = CreateServer::request(11, &[], project.as_str())?;
assert!(!CreateServer::EXPERIMENTAL);
# let _ = (intent, request);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The quota and pending count above are synthetic, not defaults. Check stock,
zone, datacenter, eligibility, the exact product, options, one-time and
recurring charges, commitment and outstanding or unresolved orders. A
matching pending order blocks a new order. Bind independently verified cost
and current `RemoteState::Satisfied` to `prepared.review` with the precise
`Operation::RISK`, short-lived validity, context and fresh `PlanStorage`.
Keep the authorized handle across `execute_blocking`, `execute_async`
or `execute_local_async`. Neither the review nor the permit is a distributed
lock. Serialize concurrent attempts in your application and persist the
decision and resulting service IDs securely. Do not retain request bodies.

### Phoenix action map

The [decision map](../scripts/scaleway_catalog/dedicated.py) is additive to
the schema and SDK-backed required fields. Do not send a guessed boot flag,
a null as a patch operation or a zero-valued resource ID. Send explicit
empty lists for intentional replacement. The generated marker picks
the method, route and success type. In this table, “empty” means HTTP 204
with no response body; Phoenix objects require JSON 200.

| Operations | `DedicatedChange` and important checks | Result or verification |
| --- | --- | --- |
| `CreateServer`, `CreateFailoverIPs` | `Order`. Explicit project, server option IDs (possibly empty) or 1–128 failovers within quota. | Service or counted service list. Never interpret a service ID as the server/IP. |
| `GetService`, `DeleteService` | `ServiceStatus` or `Terminate`. Check the exact service, charges and dependencies. | Service with matching ID. |
| `SubscribeServerOption`, `SubscribeStorageOptions` | `Subscribe` with current server, remaining quota, no pending match. Check existing options and compatibility. | Service or service list matching the order size. |
| `DeleteServer` | `Release` with a stable server, verified backup and permission to erase storage. | Empty. Check for remaining services. |
| `StartServer`, `StopServer`, `RebootServer` | `Power` with stopped for start or ready for stop/reboot. Each sends `{}`. | Empty. Check boot, availability and charges. |
| `UpdateServer`, `UpdateServerTags` | `Configure` (including the exact optional IPv6 choice) or `ReplaceTags`. | Matching server. Confirm network reachability independently. |
| `UpdateServerBackup` | `BackupAccess` with observed backup ID; enabling autologin or disabling ACL needs explicit widening. | Matching backup and requested flags. |
| `InstallServer`, `UpdateRaid`, `CancelServerInstall` | `Install`, `RebuildRaid` or `CancelInstall`. The last requires installing state and sends no body. | Install status or empty. Check disk and install inventory before any follow-up. |
| `StartBMCAccess`, `StopBMCAccess` | `OpenBmc` or `CloseBmc`. Confirm BMC capability, installation delay and one reviewed unicast IPv4 source. | Empty. Re-read BMC status, verify closure and expiry. |
| `StartRescue`, `StopRescue` | `Rescue` with compatible rescue OS, or `ExitRescue` while in rescue. | Protected access details or empty. Confirm normal boot before removing alternate access. |
| `AttachFailoverIPs`, `DetachFailoverIPs`, `DeleteFailoverIP` | `Attach` with target server, `Detach` or `Terminate`. Check current assignments, quota and downstream routing. | Empty. Check each IP separately. |
| `AttachFailoverIPToMacAddress`, `DetachFailoverIPFromMacAddress`, `UpdateReverse` | `Mac` for association changes or `Reverse` for publication. Review MAC family, existing binding and DNS ownership. | IP with matching `ip_id`, not the failover wrapper. |

Use `.sensitive()` on order and subscription receipts, both service actions,
install, start rescue, server updates, backup and tag operations. The
server supplied as evidence must come from a fresh `GetServer` for the
same account, ID and zone. Stable means ready or stopped. BMC access for
recovery can also use rescue, error or installing state. For `OpenBmc`, supply independent elapsed time since the last completed
installation. A value below one hour fails locally. Verify availability
and eligibility independently.

Before any disk change, inventory **every** page and build `DedicatedDisk`
entries with the verified server ID, physical ID, connector and byte capacity.
Verify the OS via `GetOS` with the target server, check provider-specific
password and hostname policies independently and confirm all credentials,
licenses, bindings and boot requirements. The SDK does not execute remote
regexes. It requires positive, explicit custom capacities, allowed filesystems,
bounded mount paths, usable login evidence and enough space per connector.
Do not rely on an implicit “use remaining space” convention. Specify the
RAID level, distinct disks and valid widths. Limits are 128 devices and
partitions and 32 RAID arrays. Allow for controller and filesystem overhead
outside these logical checks. Cancellation is **not** a rollback.

### Experimental action map

The [pinned SDK comments](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/dedibox/v1/dedibox_sdk.go#L7969)
give the IPv6 allocation hierarchy. One /48 per organization, /56s tied
to server quota, and /64s tied to failover IP quota. For a root order
confirm one remaining /48. For a subnet confirm nonzero remaining quota
and an aligned /48 to /56 or /56 to /64 step. For DNS delegation provide
two to five distinct nameservers or an explicit empty list to clear.

All rows additionally require `.experimental()`. Add `.sensitive()` to
`CreateRpnSan` and `ChangeServerPassword`. Use the same access family as
the read operation, never a different generation's group ID. SDK-only
success is the source-projected object or empty 2xx, not a promise of 204.

| Operations | `DedicatedChange` and required follow-up |
| --- | --- |
| `CreateIPv6Block`, `CreateIPv6BlockSubnet` | `Order` or `Subnet` with the observed parent ID, network and prefix. Confirm remaining quota and subnet availability first. Re-list blocks and children, not just the first block. |
| `UpdateIPv6Block`, `DeleteIPv6Block` | `Delegate` for a complete nameserver replacement including clear; `Terminate` after reviewing all subnets. Check DNS delegation status and routes. |
| `CreateRpnSan`, `DeleteRpnSan` | `Order`, then check the service receipt and actual SAN; `Terminate` only with verified backups and all clients disconnected. |
| `AddIP`, `RemoveIP` | `GrantSan` or `RevokeSan` with active SAN detail and respectively `ListAvailableIPs` or `ListIPs` for that SAN. Review reachability and RPN compatibility. DELETE has a JSON `ip_ids` body. Re-read the access list. |
| `CreateRpnGroup`, `AddRpnGroupMembers`, `CreateRpnV2Group`, `AddRpnV2Members` | `Connect`. Confirm capability, owner and effects on isolation. Keep v1 server and SAN-server lists distinct. Check v2 type (standard or QinQ) and re-list members. |
| `DeleteRpnGroupMembers`, `LeaveRpnGroup`, `DeleteRpnV2Members` | `Disconnect`. Use member IDs, not server IDs. Both member DELETEs carry JSON lists. Confirm alternate access and check each member. |
| `RpnGroupInvite`, `AcceptRpnInvite`, `RefuseRpnInvite` | `InviteExternal`, `AcceptInvite` or `RejectInvite`. Review cross-account sharing. Match the exact member and group on a fresh invitation page for acceptance/refusal. These two POSTs are bodyless. |
| `UpdateRpnGroupName`, `UpdateRpnV2GroupName`, `DeleteRpnGroup`, `DeleteRpnV2Group` | `RenameGroup` or `Terminate`. Review dependent connectivity and recheck the selected generation. |
| `UpdateRpnV2VlanForMembers` | `Vlan` with active group detail, a current member page for it and explicit 0–3967. Select only active, unique IDs on that page. Check switch and guest settings, group logs and connectivity. |
| `EnableRpnV2GroupCompatibility`, `DisableRpnV2GroupCompatibility` | `Bridge` with both active groups and the v1 ID, or `Unbridge` with current compatible v2 detail and `{}`. Confirm the new reachability boundary from both groups. |
| VPS `CreateServer`, `DeleteServer` | `Order` selecting project, offer, OS, location, hostname and optional SSH key; `ReleaseVps` only after securing data and confirming costs. Both return VPS server objects. |
| VPS `ChangeServerHostname`, `ChangeServerPassword` | `RenameVps` or `ResetVpsPassword`. Confirm administrator and recovery access. Protect the new password even if the response fails. |
| VPS `ManageServerPower`, `ReinstallServer` | `PowerVps` with `power_on` from stopped or `power_off`/`reboot` from active; `ReinstallVps` after backing up storage and confirming replacement access. Poll VPS server status. |

Existing VPS mutations require an independent, same-account `GetServer`
from the **VPS** module. A ready HTTP receipt need not mean a completed
power transition, installation or deletion. Linked RPN operations require
independent membership and owner checks. Keep each observed page bound to
the scope and parent that produced it; these replies do not all contain
parent IDs or account echoes. The SDK cannot infer an omitted parent.

### Secrets and uncertainty

Borrow protected password storage for both the reviewed and actual record.
The same borrowed slice is required; matching bytes from another allocation
do not authorize substitution. The control client sanitizes its owned wire
snapshot and execution scratch. The caller must clear its own sources,
inspection copies, response copies and any transport buffers it owns. Do not
put credentials in names, logs, permit contexts, durable plans or diagnostics.

Keep the dispatch handle when cancelling. Never retry a spent handle or
interpret a decode failure as proof of non-application. A dropped future may
be `PossiblySent`; a provider error can be `ResponseStarted`; HTTP delivery
can be `Checked` even if the product rejects the receipt. Re-read inventory,
services, billing, membership and logs using separate authorized reads.
Record applied, not-applied or partial effects only from independent evidence;
use `reconcile` when the dispatch is eligible. If unresolved, stop and
escalate to the account owner. Reconcile one-time access and passwords
through the authorized recovery process, not a second speculative change.
Even `NotSent` requires a fresh decision and a new permit. No live calls
are made by the fixtures.
