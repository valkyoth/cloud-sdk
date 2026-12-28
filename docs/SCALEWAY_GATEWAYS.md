# Scaleway Public Gateways v2

Enable `control` and use `cloud_sdk_scaleway::control::vpc_gw::v2::api`.
All 27 operations use the [zonal v2 contract](https://www.scaleway.com/en/developers/api/public-gateway/v2/schema.yml)
and [checked control client](SCALEWAY_CONTROL.md). Each supports blocking,
Send async and local async. No v1 fallback, DHCP objects, DHCP entries or
silent migration. See [the v2 migration guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/public-gateways/reference-content/understanding-v2.mdx).

## Scope and effects

Select `Locality::Zonal` on the operation's own route. Bind a Project
(prefer `AccountScope::OrganizationProject`) except for the type catalog.
Use `Intent::default().sensitive()` for protected responses. For gateway
and IP lists always pass the matching `PROJECT_ID`. Pages start at one
and have at most 100 results. ListGatewayTypes is not paginated.
Explicit `include_legacy` is only for inventory, never mutation authority.

Supply `Intent::public_gateway` with a fresh `GatewayReview::new::<Operation>`
for writes and child operations that cannot prove project ownership in
their response. Verify project, zone, IPAM mode and current resource state
first. An ID is not independent ownership evidence. A review names one
operation; changing product approval replaces it. Use the exact path ID,
the parent gateway ID for PAT creation/replacement and network attachment,
or `None` for a new gateway or flexible IP. For PAT and network lists use
a reviewed gateway ID, or `gateway_ids` for the entire ordered selector.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, GatewayReview, Intent, vpc_gw::v2::api::CreateGatewayNetwork,
};
use cloud_sdk_scaleway::identity::{ProjectId, ResourceId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    .map_err(|_| ContractError::Value)?;
let gateway = ResourceId::new("33333333-3333-4333-8333-333333333333")
    .map_err(|_| ContractError::Value)?;
let network = ResourceId::new("44444444-4444-4444-8444-444444444444")
    .map_err(|_| ContractError::Value)?;
let review = GatewayReview::new::<CreateGatewayNetwork>(
    project, Zone::FrPar1, Some(gateway),
).peer(network);
let intent = Intent::default().sensitive().public_gateway(review);
let request = CreateGatewayNetwork::request(
    gateway.as_str(), network.as_str(), true, false,
)?;
# let _ = (intent, request);
# Ok::<(), ContractError>(())
```

## Review checklist

- Verify the target product before changing forwarding rules. Public
  Gateways forward IPv4 only, and static NAT does not support Managed
  Databases for PostgreSQL or MySQL. See [provider limitations](https://github.com/scaleway/docs-content/blob/220b0a92aca99f8ead14d6806f940d21f4d41443/pages/public-gateways/troubleshooting/gw-limitations.mdx).
- `CreateGateway` and `CreateIP` are billable mutations. Confirm `offer`
  from ListGatewayTypes for creation and offer changes. UpgradeGateway
  is billable and disruptive even with `{}` (software only). Plan downtime.
  Confirm outbound SMTP with `allow_smtp`. Deleting the gateway and
  releasing its IP requires `release_ip` in addition to `delete_ip=true`.
- `peer` binds the existing IP on gateway creation, the Private Network
  on attachment or the destination gateway on IP reassignment.
  Use `reservation` for an IPAM booking verified on that network.
  Enabling a default route requires `advertise_default_route` and cannot
  explicitly disable masquerade. Review the affected [network and routing
  scope](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/public-gateways/how-to/configure-a-public-gateway.mdx).
- UpdateIP detaches with `gateway_id: ""` and `detach_ip()`. An empty
  reverse clears DNS. Neither is equivalent to omission or JSON null.
  Verify an IP is free before release.
- The [bastion guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/public-gateways/how-to/use-ssh-bastion.mdx)
  distinguishes default port 61000 from custom ports 1024 through 59999.
  Check existing NAT ports and all Project SSH keys. First activation
  can expose every IPv4 source: explicitly confirm `bastion(true)`.
  Use `bastion(false)` for restricted additions, port changes or key
  refresh. Recheck the existing allowlist: adding a narrow range does
  not remove a wider one. Delete uses the validated IPv4 network and
  prefix as separate final path components, matching the
  [pinned SDK](https://github.com/scaleway/scaleway-sdk-go/blob/12bf62aead45535f1a6f537530fa84e81b78a2e5/api/vpcgw/v2/vpcgw_sdk.go).
- For PAT changes, verify the existing rules, target reachability and
  active bastion port, then supply `pat_listener(Some(port))` or
  `pat_listener(None)` when disabled. This client accepts RFC 1918 targets
  and ports 1 through 65535. TCP and UDP can share a public port, but
  `both` overlaps either protocol. A PUT replaces the entire PAT or
  bastion collection and requires `replace_all()`, even when empty.
  The client bounds lists to 256 input entries and text to 1024 bytes.

Consult `Operation::RISK` and [one-attempt execution](SCALEWAY_CONTROL_EXECUTION.md).
Product evidence does not grant transport permissions, replace price review
or establish current state. JSON success is HTTP 200; deleting a bastion
range, IP or PAT rule returns empty 204. Gateway and network deletion
instead return resources. Observe their status; do not treat an accepted
transition as complete. Reconcile cancellations, partial upgrades and
uncertain writes before a new authorization. The fixtures make no calls
to Scaleway.
