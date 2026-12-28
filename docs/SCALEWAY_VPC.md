# Scaleway VPC and IPAM

Use the [typed control client](SCALEWAY_CONTROL.md) with `control` enabled.
All requests use regional control routes under `api.scaleway.com`, including
queries about zonal IPs. Use `Locality::Regional` with `fr-par`, `nl-ams`,
`pl-waw` or `it-mil`. A resource UUID is not a region/UUID pair, URL or SRN.

## Read selection (C30)

Use `Intent::default().sensitive()` for **every** read. Keep addresses,
peer information, rules, routes, assignments and tags out of logs.
`read_blocking`, `read_async` (Send), and `read_local_async` each perform
one attempt. They do not iterate, retry or follow redirects. An authorized
prepared read with `Decision::Read` exercises the same decoders.

| Module under `control` | Operations | Binding |
| --- | --- | --- |
| `vpc::v2::api` | `GetVPC`, `ListVPCs` | ID, account, regional identity and selected flags |
| same | `GetPrivateNetwork`, `ListPrivateNetworks`, `ListSubnets` | Network, VPC, subnet and project identities, DHCP and access selection |
| same | `GetVPCConnector`, `ListVPCConnectors`, `ListSubnetOverlaps` | Local versus target VPC, status and actual intersecting subnet pairs |
| same | `GetIngressRule`, `ListIngressRules` | Source, destination IP family and private network |
| same | `GetAcl`, `GetRoute` | Required ACL family, policy and port ranges; route identity and destination |
| `vpc::v2::routes_with_nexthop` | `ListRoutesWithNexthop` | **Experimental**. Require both `experimental()` and `sensitive()`, and a VPC filter |
| `ipam::v1::api` | `GetIP`, `ListIPs` | Allocation, source pool, attachment, address family, zone and reverse addresses |

Use project scope, optionally with its organization. For lists with a
`project_id` selector, explicitly set the bound project. An organization-only
selection is also supported for lists of VPCs, private networks, ingress rules
and connectors, with `organization_id` and an organization echo on every row.
Never infer the owner of the origin connector from the peer's account.

All eight list operations use `page` (from 1), `page_size` (1–100) and
`total_count` in the body. Preserve selection, account and region across
bounded [page observations](SCALEWAY_PAGINATION.md). Use repeated field
values for array filters. A page is checked in full, including duplicate IDs
and mismatched nested resources, before typed access. Success is JSON 200.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, Operation, ipam::v1::api::ListIPs,
    vpc::v2::routes_with_nexthop::ListRoutesWithNexthop,
};
use cloud_sdk_scaleway::identity::{Locality, Region};

let project = "11111111-1111-4111-8111-111111111111";
let network = "44444444-4444-4444-8444-444444444444";
let _route = ListIPs::route(Locality::Regional(Region::FrPar))?;
let _selection = ListIPs::request()?
    .with(ListIPs::PROJECT_ID, project)?
    .with(ListIPs::PRIVATE_NETWORK_ID, network)?
    .with(ListIPs::ATTACHED, false)?
    .with(ListIPs::PAGE, 1)?
    .with(ListIPs::PAGE_SIZE, 25)?;
let _intent = Intent::default().sensitive();

let _routes = ListRoutesWithNexthop::request()?
    .with(ListRoutesWithNexthop::VPC_ID, "33333333-3333-4333-8333-333333333333")?
    .with(ListRoutesWithNexthop::CONTAINS, "10.0.0.0/8")?;
let _experimental = Intent::default().sensitive().experimental();
# Ok::<(), ContractError>(())
```

### Identity limits

For `GetRoute`, confirm the returned VPC independently; the path only
specifies the route ID. ACLs and overlap reports do not reliably echo
a VPC or connector ID. Before reading these resources, verify the selected
IDs' membership using a trusted inventory. Authenticate the exact path;
an omitted owner, parent or SRN is not independent ownership evidence.
`ListIPs.vpc_id` selects the owning resource's VPC, which the IP model does
not normally expose. `source_vpc_id` instead binds the source pool. Neither
is interchangeable with a private network or subnet ID. The zonal pool
must match the route region and any zone or SRN supplied. Private Network
membership does not establish a right to use an address.

The [unlisted NIC views](SCALEWAY_SCOPE_RESEARCH.md) are not assigned
operations. Do not construct them by guessing a path or joining other APIs.
The separately reviewed unlisted next-hop view has tool evidence, not a
direct HTTP support guarantee. There is no ordinary route-list fallback.

### Address semantics and bounds

- Parse IPs with `core::net`. Reject zone suffixes, ambiguous IPv4-mapped
  IPv6, non-decimal masks, zero padding, exponents and out-of-family lengths.
  Do not rewrite the request. Subnets and route destinations must have
  zero host bits. A match (ACL, ingress source or `contains`) uses the prefix;
  a [private IP allocation](https://www.scaleway.com/en/docs/vpc/concepts/)
  retains its host bits. `contains` tests the **entire** route destination.
- A Network ACL is single-family. Match fields may contain host bits as in
  the [ACL examples](https://www.scaleway.com/en/docs/vpc/reference-content/understanding-nacls/).
  Allow only known actions and protocols. Port intervals are inclusive and
  ordered within 0–65535. Unknown policy is not proof of traffic isolation.
- In addition to the [wire limits](SCALEWAY_WIRE.md), bound ID and tag
  selections to 256 unique items, labels to 256 bytes, nested subnets to 64,
  reverse entries to 256 and ACL rules to 1024. These are client ceilings,
  not service quotas. Nested networks cannot overlap within a single parent.
  Do not infer cross-VPC exclusivity from a partial inventory.
- Offline fixtures use the locked [VPC and IPAM schemas](SCALEWAY_SOURCE_INVENTORY.md)
  and ledger. `cargo test -p cloud-sdk-scaleway --features control --lib control::api::tests::vpc`
  checks exact targets, protected observations and all three execution modes.
  No live resource, permissions or availability claims are made.

## Changes (C31)

Use `Intent::vpc_change(account, region, VpcChange::...)` with a **project**
scope. The first variant argument is the approved typed record. Compare it
against an independent change plan; approval is not obtained by just
rebuilding or borrowing the same request. The SDK checks the operation,
account (including the organization if supplied), region, all path/body
values, array order and presence including nulls. Another product review
replaces this one. Hold the reviewed request and any checked observations
through dispatch. This review is local evidence, not a server transaction.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, Intent, VpcChange, vpc::v2::api::SetAcl},
    identity::{AccountScope, ProjectId, Region},
};
let project = "11111111-1111-4111-8111-111111111111";
let account = AccountScope::Project(ProjectId::new(project).map_err(|_| ContractError::Value)?);
let vpc = "33333333-3333-4333-8333-333333333333";
// This is a complete IPv4 replacement, dropping all unmatched traffic.
// Confirm recovery access, the original rule set and the impact first.
let reviewed = SetAcl::request(vpc, &[], false, "drop")?;
let _intent = Intent::default().sensitive().vpc_change(
    account, Region::FrPar, VpcChange::ReplaceAcl(&reviewed, false, false));
# Ok::<(), ContractError>(())
```

Start with `client.prepare`, privately inspect its bytes, then follow the
[separate approval and execution steps](SCALEWAY_CONTROL.md#execute) with a
short validity window, fresh permit context and the exact operation risk.
For a prerequisite, require a fresh read and `RemoteState::Satisfied`.
Neither a valid handle nor a prior read proves the remote state is unchanged.
Use only one of `execute_blocking`, `execute_async` or `execute_local_async`.

| Operation | `VpcChange` variant | Additional review |
| --- | --- | --- |
| `CreateVPC`, `UpdateVPC` | `CreateVpc`, `UpdateVpc` | Placement, routing, transitivity or metadata |
| `DeleteVPC` | `DeleteVpc` | `GetVPC`, whether default, zero private networks, dependencies removed |
| `EnableRouting` | `EnableRouting` | `GetVPC`, currently disabled; permanent |
| `EnableCustomRoutesPropagation` | `EnableCustomRoutesPropagation` | **Experimental**, `GetVPC`, eligible legacy routing and propagation currently off; permanent |
| `CreatePrivateNetwork`, `UpdatePrivateNetwork`, `DeletePrivateNetwork` | Same spellings | Placement, propagation or complete detachment and no IP reservations |
| `EnableDHCP` | `EnableDhcp` | `GetPrivateNetwork`, currently disabled; permanent |
| `CreateVPCConnector`, `UpdateVPCConnector`, `DeleteVPCConnector` | `CreateConnector`, `UpdateConnector`, `DeleteConnector` | Distinct origin and peer, consent and connectivity; creation requires **billable mutation** approval |
| `EnableObjectStoragePrivateAccess`, `DisableObjectStoragePrivateAccess` | `EnableAccess`, `DisableAccess` | Explicit nonempty selection to enable; disable affects the VPC |
| `AddPrivateNetworkObjectStoragePrivateAccess`, `DeletePrivateNetworkObjectStoragePrivateAccess`, `SetPrivateNetworksObjectStoragePrivateAccess` | `AddAccess`, `RemoveAccess`, `ReplaceAccess` | One association versus complete replacement (empty clears) |
| `CreateRoute`, `UpdateRoute`, `DeleteRoute` | Same spellings | `GetVPC`; also `GetRoute` for existing routes; whether any old/new default is affected |
| `CreateIngressRule`, `UpdateIngressRule`, `DeleteIngressRule` | `CreateIngress`, `UpdateIngress`, `DeleteIngress` | Create/update need the resulting `GetPrivateNetwork` and a flag confirming any /0 match; update also needs `GetIngressRule` |
| `SetAcl` | `ReplaceAcl` | Complete ordered replacement; flags for default accept, then any explicit accept |
| `BookIP` | `BookIp` | `GetPrivateNetwork` and source membership |
| `AttachIP`, `DetachIP`, `MoveIP` | `AttachIp`, `DetachIp`, `MoveIp` | `GetIP` and exact custom-device MACs |
| `UpdateIP`, `ReleaseIP`, `ReleaseIPSet` | `UpdateIp`, `ReleaseIp`, `ReleaseSet` | `GetIP` per ID, supplied in order for a nonempty batch; release requires unattached IPs |

Additionally set `sensitive()` for creating or updating ingress rules,
updating routes, replacing ACLs, and enabling, adding or replacing Object
Storage private access. The legacy propagation operation requires
`experimental()`. None of these opts into a cost or destructive action.

The JSON constructors add required operands for moves, batch release,
route creation, connector creation and access enablement. Follow the
generated type for optional fields. `EnableRouting`, `EnableDHCP`, legacy
propagation and even DELETE `ReleaseIP` send `{}`. Access disable and
the VPC DELETE operations are bodyless. DELETE and `ReleaseIPSet` return
empty 204; other mutations return JSON 200, except the SDK-only legacy
action which uses the reviewed JSON 2XX policy.

### Preconditions and effects

- A PATCH must select a change. Omission, explicit null, false and an empty
  array are distinct. Nullable tags or descriptions may explicitly request
  clearing; require a cleared echo. Never null a name, required association,
  route destination or switch. A hop can be nulled only when explicitly
  replacing the observed hop with another kind. Verify the resulting hop.
- Omitting `CreatePrivateNetwork.vpc_id` accepts the project's
  [placement behavior](https://www.scaleway.com/en/docs/vpc/concepts/).
  Prefer an explicit VPC. For custom prefixes this client accepts canonical
  RFC 1918 IPv4 networks with usable hosts and unique-local IPv6 /64s, and
  rejects overlap within the request. This is a conservative input policy,
  not a claim that the service accepts all such networks. Check existing
  allocations, [reserved ranges](https://www.scaleway.com/en/docs/vpc/reference-content/private-networks-reserved-prefixes/)
  and [network sizing](https://www.scaleway.com/en/docs/vpc/how-to/create-private-network/)
  before provisioning. Verify every access association belongs to the VPC.
- Confirm routing and legacy eligibility, the exact next hop and its
  membership in the VPC. Supply one next-hop kind on creation. Update or
  delete only writable custom routes. Changing a default or enabling
  [route propagation](https://www.scaleway.com/en/docs/vpc/reference-content/understanding-routing/)
  can move traffic for multiple networks. Check any broader prefix and
  effective first-match ACL policy, not just the two ACL consent flags.
  Use `AclRuleInput::object` with a description, or
  `AclRuleInput::without_description` for the required explicit JSON null.
  For ingress, verify the resulting local address belongs to the observed
  destination network. Keep an independent recovery path.
- Booking is limited to a Private Network source. A requested host is a
  bare IP, not a CIDR. Request IPv6 explicitly. Family, usable host range
  and observed network are checked; free capacity remains server-side.
  Reserve and attach only supported custom devices here. Use the owning
  product API for standard resources. Verify reverse DNS authority and
  each reverse address within its allocation. A missing reverse address
  means the allocation's own IP.
- Reread after changes. A successful response may establish an assignment
  or a flag but not convergence, reachability, peer consent, absence of
  other dependencies or a locked snapshot. Empty 204 has no identity echo.
  Recheck both the selected relationships and affected neighbors.

### Failed delivery

There is no automatic retry or rollback. Retain the authorized handle.
A definitely unsent failure is different from a cancelled dispatch, an
exhausted pool, a conflict, or a reply rejected after HTTP success.
Cancellation can consume the single attempt even before first poll.
Inspect `delivery()` and the error's delivery phase. A `CallError::Decode`
can accompany `Delivery::Checked` because transport validation already
passed; it **does not** prove non-application. Verify the outcome externally.
Use `reconcile` only for an eligible uncertain attempt after conclusive
observation. Never replay a possibly applied request or a whole partial batch.

On a conflict or capacity failure refresh the relevant network, route,
rule set or pool before considering a new plan. For a lost create response,
identify the exact resulting resource from scoped inventory and independently
verified attributes; do not assume a name is unique. For a move, confirm
the original allocation, pool and new device. For release sets, reread
each ID separately, account for concurrent changes and record partial
results. A permission error is not proof of deletion. If observation is
inconclusive stop and investigate. A new action needs new authority.
