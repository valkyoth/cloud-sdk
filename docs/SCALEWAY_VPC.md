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
