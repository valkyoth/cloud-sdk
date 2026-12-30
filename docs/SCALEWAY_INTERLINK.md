# Scaleway InterLink and Site-to-Site VPN

Use the `control` feature and [checked control client](SCALEWAY_CONTROL.md).
The 23 InterLink **v1beta1** operations and 27 Site-to-Site VPN
**v1alpha1** operations are version-specific. Treat both surfaces as
pre-GA; VPN is labeled Public Beta in the pinned guide. These are HTTP
control operations, not an IPsec implementation or tunnel data transport.

## Sources and scope

The December 29, 2026 [inventory](../provider-drift/scaleway/inventory.json)
pins documentation build `v1.9523.0` and these public schema snapshots:

- [InterLink v1beta1](https://www.scaleway.com/en/developers/api/interlink/v1beta1/schema.yml)
  (`789b72b4af6b58c4ecafaff2b8703ead1b3e27762e0a026d68a69bfbe4800def`).
- [Site-to-Site VPN v1alpha1](https://www.scaleway.com/en/developers/api/s2s-vpn/v1alpha1/schema.yml)
  (`330e63fd3f5636b0943afa7ecdcfd882f8188b3ac3752a85acd5ed7c685197cb`).

Both use `api.scaleway.com`, regional routes and the operation-level region
set `fr-par`, `it-mil`, `nl-ams` and `pl-waw`. The InterLink overview omits
Amsterdam; the actual parameter enum and [pinned SDK sources](../provider-drift/scaleway/sdk/sources.json)
at `5b23725addde5feee4fea5c961c1191f08f79402` agree on four regions.
VPN gateway SRNs are zonal; the reported zone must belong to the region.

Use `AccountScope::OrganizationProject` and the matching `PROJECT_ID` for
project lists. PoPs, partners and VPN gateway types are catalogs. Pages
start at one, with a maximum of 100 results. Use `Intent::sensitive()`
for project reads, partner details and protected mutations. Avoid logging
pairing keys, even when supplied as a ListLinks filter, as well as tunnel
details, demarcation data, credentials and response bodies.

## InterLink

Refresh the PoP, provider and capacity independently before creating a
link. An available rate in a catalog is not a reservation. Bind the exact
rate and provider to the operation, project and region with `InterlinkReview`.
The values below illustrate local construction only.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, InterlinkReview, interlink::v1beta1::api::CreateLink,
};
use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    .map_err(|_| ContractError::Value)?;
let pop = ResourceId::new("33333333-3333-4333-8333-333333333333")
    .map_err(|_| ContractError::Value)?;
let partner = ResourceId::new("44444444-4444-4444-8444-444444444444")
    .map_err(|_| ContractError::Value)?;
let review = InterlinkReview::new::<CreateLink>(project, Region::FrPar, None)
    .hosted(pop, partner, 1000);
let intent = Intent::default().sensitive().connectivity(&review);
let request = CreateLink::request(project.as_str(), "edge", pop.as_str(), 1000)?
    .with(CreateLink::PARTNER_ID, partner.as_str())?;
# let _ = (intent, request);
# Ok::<(), ContractError>(())
```

- Hosted links need a partner and a rate between 100 and 25,000 Mbps
  supported at the chosen PoP. Partner approval and partner-side deletion
  are separate steps. Dedicated connections are listed or read, not ordered
  here. Use `dedicated` after checking remaining capacity; `peering` binds
  explicit VLAN (1 to 4094 within the available range) and peer ASN choices.
- Supply the **path ID** to `new` for existing resources. Use `peer` for
  AttachVpc and InterLink attach, set or detach policy actions. Replacing a
  policy in place can immediately change traffic. Confirm `continuity` for
  disruptive writes, including changing an existing link's ASN.

## Routing

Use `policies` to confirm the IPv4 and IPv6 IDs on link and connection
creation. On VPN set and detach, select exactly one family. Check that the
policy belongs to the correct service, project and region; the two policy
APIs and their approvals are not interchangeable. An approval is specific
to one operation. Switching product decisions replaces the previous one.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, InterlinkReview, s2s_vpn::v1alpha1::api::CreateRoutingPolicy,
};
use cloud_sdk_scaleway::identity::{ProjectId, Region};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    .map_err(|_| ContractError::Value)?;
let incoming = ["10.1.0.0/16"];
let outgoing = ["10.2.0.0/16"];
let review = InterlinkReview::new::<CreateRoutingPolicy>(project, Region::FrPar, None)
    .filters(false, Some(&incoming), Some(&outgoing));
let intent = Intent::default().sensitive().connectivity(&review);
let request = CreateRoutingPolicy::request(project.as_str(), "branch", false)?
    .with(CreateRoutingPolicy::PREFIX_FILTER_IN, &incoming)?
    .with(CreateRoutingPolicy::PREFIX_FILTER_OUT, &outgoing)?;
# let _ = (intent, request);
# Ok::<(), ContractError>(())
```

`filters` confirms the family and both exact ordered inputs. Omit a patch
field to leave it untouched; `Some(&[])` clears that direction. Prefixes
must be network-aligned and match the family. `default_routes` is needed
for a default or a combined size covering an entire family, conservatively
counting overlaps. The SDK limits each set to 256 entries. A successful
write must return the submitted filters, allowing reordering. Independently
check routes for unintended overlap and competing paths. Enable announcements
only with `propagate` after checking both directions; traffic is blocked
by default. Disabling propagation interrupts traffic.

## Site-to-Site VPN

- Check ListVpnGatewayTypes for price class, bandwidth, available zones
  and connection limit. Confirm `vpn_gateway` with the immutable Private
  Network and optional zone. Select one public tunnel configuration, with
  one of IPv4, IPv6 or dual stack for `PUBLIC_TUNNEL_CONFIG`. The older
  `PUBLIC_CONFIG` is deprecated. Use `reservations` for explicit public
  and private IPAM IDs, ordered IPv4 then IPv6 for each side.
- Confirm `customer` with the public addresses and ASN included in the
  request. At least one public address is needed on creation. ASN 12876
  is reserved for Scaleway. Confirm `tunnel` with both ready gateways,
  address family and remaining capacity. Supply matching BGP peers in pairs
  or let the provider assign both. The SDK limits each proposal list to
  32 entries. Use compatible, independently reviewed peer settings.
- Use `secret(Some(id), revision)` for a Secret Manager reference or
  `generate_secret` to explicitly approve automatic creation. A changed
  secret ID in UpdateConnection requires an explicit revision. A revision
  alone retains the current ID. RenewConnectionPsk uses `renew(Some(true))`
  for a new revision, `renew(Some(false))` for the latest, or `renew(None)`
  to acknowledge the service default. Never put a raw key in a request.
- Prefer the returned secret reference and revision. A deprecated
  `pre_shared_key` may still appear on creation or renewal. Inspect it
  only inside the protected text callback and drop the response promptly.
  The client clears transport scratch space; callers remain responsible
  for their own copies, input storage and logs.

## Execution and recovery

All 50 rows support blocking, Send async and local async. Prepare the
request with the reviewed intent and inspect the snapshot privately.
Confirm any required remote precondition and use independent workflow
cost approval for link, connection and both gateway creations. The SDK
cannot verify current prices, physical capacity, provider approval or
failover readiness offline. Check a working alternate path or explicitly
accept downtime before `continuity`. Never infer redundancy from a
successful HTTP status: inspect each link, tunnel, BGP family and policy.
Provisioning, limited connectivity, failed and down states are data.

A cancellation, malformed success or lost response may follow a provider
change. Re-read state and reconcile the actual effects, including external
partner actions, allocations and Secret Manager revisions. Do not retry
a creation or rotation blindly. Check the [execution evidence](../provider-drift/scaleway/control-execution.jsonl)
with `python3 scripts/check_scaleway_control_execution.py`; the tests use
fixtures only.
