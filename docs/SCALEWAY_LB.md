# Scaleway Load Balancer

Use `cloud_sdk_scaleway::control::lb::v1::zoned` with the `control` feature.
The [implementation plan](scaleway-commit-plan.md) and generated route select
`/lb/v1/zones/{zone}`, not the deprecated regional SDK surface. A zone is
part of the trusted destination, never a free-form input. The examples below
construct records only; no transport or credentials are needed.

## C35: observations

The zonal `ListLbTypes` catalog can ignore `page_size`. Use
`ListLbTypes::request()?` without that option to read the default page
and check the observed count against `total_count`. A response exceeding
the requested size or the 100-item ceiling is rejected, never truncated.
The SDK does not retry, follow a provider URL or fetch another page here.

All 21 reads are GET without a body. For example:

```rust
use cloud_sdk_scaleway::control::{ContractError, Intent, lb::v1::zoned::ListLbs};

fn main() -> Result<(), ContractError> {
    let project = "11111111-1111-4111-8111-111111111111";
    let request = ListLbs::request()?
        .with(ListLbs::PROJECT_ID, project)?
        .with(ListLbs::TAGS, &["live", "blue"])?
        .with(ListLbs::PAGE_SIZE, 25)?
        .with(ListLbs::PAGE, 1)?;
    let intent = Intent::default().sensitive();
    // Supply request and intent to the account- and zone-bound ControlClient.
    let _ = (request, intent);
    Ok(())
}
```

| Operation(s) | Binding or result |
| --- | --- |
| `GetLb`, `ListLbs` | LB identity, owner, instances, addresses and subscriber; ID filters and any matching tag |
| `ListLbTypes` | Catalog; stock is observational, bandwidth is unsigned, not a quotation |
| `GetIp`, `ListIPs` | IP resource, owner, family, literal address and tags |
| `GetBackend`, `ListBackends` | Parent LB, protocol, port, pool and health check |
| `GetFrontend`, `ListFrontends` | Parent LB, port, backend and certificate references |
| `GetAcl`, `ListAcls` | Parent frontend, index, CIDR and redirect |
| `GetRoute`, `ListRoutes` | Frontend, backend and a single match selector |
| `GetCertificate`, `ListCertificates` | Metadata only, including status and type |
| `GetSubscriber`, `ListSubscriber` | Email or webhook configuration is protected and inert |
| `ListLbPrivateNetworks`, `ListFailoverGroups` | Attachment parent, IPAM filter, regional peer zones and at most one active LB |
| `GetLbStats`, `ListBackendStats` | Unpaged and paged respectively; instance, backend filter, server IP and state |

Use `Intent::sensitive()` for every read except `ListLbTypes`, `GetIp` and
`ListIPs`. Require an account except for the type catalog. Supply an explicit
matching project filter (organization for an organization-only scope) when
listing LBs, subscribers or IPs. `ListFailoverGroups` requires the project;
`ListRoutes` requires a frontend filter here even though the wire permits an
unfiltered search. Filters are not authorization. The service must still
authorize every ID, especially child-only operations with no owner in the
response. Check returned SRNs, scope and parent IDs when present; require the
addressed parent on child lists. A summary is not a full parent observation.

For a flexible IP, `Ip::IPAM_IP_ID` and `Ip::IPAM_IP_SRN` identify the
associated allocation, not the flexible IP itself. Both may be null.
An IPAM record's `ip_srn` refers to its own ID, including after a transfer.
Private-network references use `private_network_srn`. When supplied, these
names must match the service, locality and corresponding ID if present.

All `List*` operations expose checked page metadata. Arrays use repeated query
keys in source order. Do not infer completion from an unverified count, follow
a response URL, or act on an unfamiliar state. Statistics are checked in one
pass without assuming one row per backend or allocating an ID table. Use
`ListBackendStats` if the aggregate does not fit the bounded response buffer.
LB-specific checks cap input filters and nested identity sets at 256, names
at 255 bytes and URI-like values at 2,048 bytes, in addition to shared codec,
schema and page limits. URLs never become request destinations. PEM markers
and key-bearing members, even in nested extensions, are rejected; observations
are protected views, not safe to log or reuse as public configuration.

## C36: mutations

Start with the exact request independently reviewed by the operator. Bind
the account, zone, generated operation and consequence with `LbReview::new`,
then `Intent::review_lb`. A later product setter replaces the earlier
approval. Review is checked against *all* assigned fields, including query
flags, array order, nested settings and explicit null versus omission.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, Intent, LbChange, LbReview, lb::v1::zoned::CreateLb},
    identity::{AccountScope, ProjectId, Zone},
};

fn main() -> Result<(), ContractError> {
    let id = "11111111-1111-4111-8111-111111111111";
    let project = ProjectId::new(id).map_err(|_| ContractError::Scope)?;
    let expected = CreateLb::request("edge", false, "LB-S")?
        .with(CreateLb::PROJECT_ID, id)?;
    let review = LbReview::new(AccountScope::Project(project), Zone::FrPar1,
        LbChange::Provision, &expected).traffic_change();
    let intent = Intent::default().sensitive().review_lb(review);
    let request = CreateLb::request("edge", false, "LB-S")?
        .with(CreateLb::PROJECT_ID, id)?;
    // Prepare with the matching client and inspect the exact wire plan privately.
    let _ = (request, intent);
    Ok(())
}
```

In the table, T requires `LbReview::traffic_change()` (possible exposure,
interruption or redirection); S requires `Intent::sensitive()` for protected
output. Neither replaces a separate, exact risk decision and single-use permit.

| Operation | `LbChange` | T | S |
| --- | --- | --- | --- |
| `CreateLb` | `Provision` | yes | yes |
| `CreateIp` | `Provision` | no | no |
| `MigrateLb` | `Resize` | yes | yes |
| `UpdateLb` | `Replace` | yes | yes |
| `UpdateIp` | `Replace` | yes | no |
| `DeleteLb` | `DeleteKeepingIps` or `DeleteReleasingIps` (explicit `release_ip`) | yes | no |
| `ReleaseIp` | `ReleaseIp` | yes | no |
| `TransferToIpam` | `Transfer` plus `Intent::experimental()` | yes | no |
| `MoveRegionalIpamIP` | `Failover` | yes | no |
| `AttachIpamIP`, `AttachPrivateNetwork` | `Add` | yes | yes |
| `DetachPrivateNetwork` | `Remove` | yes | no |
| `CreateFrontend`, `CreateBackend`, `AddBackendServers`, `CreateAcl` | `Add` | yes | yes |
| `UpdateFrontend`, `UpdateBackend`, `UpdateHealthCheck`, `UpdateAcl` | `Replace` | yes | yes |
| `SetBackendServers`, `SetAcls` | `Replace` for a nonempty set; `Clear` for an empty one | yes | yes |
| `RemoveBackendServers` | `Remove` | yes | yes |
| `DeleteBackend`, `DeleteFrontend`, `DeleteAcl`, `DeleteCertificate`, `DeleteRoute` | `Remove` | yes | no |
| `CreateRoute` | `Add` and route evidence | yes | no |
| `UpdateRoute` | `Replace` and route evidence | yes | no |
| `CreateCertificate` | `Issue` (managed) or `Import` (custom) | no | yes |
| `UpdateCertificate` | `Configure` (rename only) | no | yes |
| `CreateSubscriber`, `UpdateSubscriber`, `SubscribeToLb` | `Notify` | no | yes |
| `UnsubscribeFromLb` | `Remove` | no | yes |
| `DeleteSubscriber` | `Remove` | no | no |

The reviewed catalog adds `match` to `CreateRoute`, `UpdateRoute` and
`UpdateAcl`, and requires `assign_flexible_ip` and `type` on `CreateLb`.
This explicitly accepts or declines the documented default allocation of
a public IPv4. The SDK supplement already adds `CreateAcl.match`, both
create-route IDs, the target ID on route update, `UpdateFrontend.enable_http3`
and `UpdateHealthCheck.check_send_proxy`. These are local safety decisions
where the public schema is incomplete, not assertions about server defaults.

### What to review

- Read the current resource and dependencies first. Use a matching project
  for creation when one is bound. Verify commercial availability and a
  monetary bound for `CreateIp` and `CreateLb` (billable mutations) and
  `MigrateLb` (billable destructive). All mutations except `CreateSubscriber`
  require a satisfied remote-state check. This is caller evidence, not an
  atomic lock against concurrent changes.
- A flexible address, an IPAM address and a private-network attachment are
  different resources. Choose one existing address source for creation or
  explicitly allocate. A pre-reserved private address is limited to one
  IPv4 ID; confirm eligibility separately. Deleting a balancer only detaches
  IPAM addresses. `TransferToIpam` is SDK-only, POST with `{}` and a JSON
  2xx reply. Compare its new ID and IP with the independent pre-transfer
  observation. The deprecated regional LB methods are not enabled.
- Treat PUT as replacement, including omitted settings. Check the effect of
  old listeners, certificates, server pools, rate limits and logging.
  Lists are capped at 256. HTTP/3 needs TLS. Origin certificate verification
  cannot be disabled without SSL bridging; that override or legacy client
  TLS also requires `LbReview::weaker_tls()`. Do not mix obsolete and
  current proxy or certificate selectors. `RemoveBackendServers` is DELETE
  **with** a body. `UpdateIp` is PATCH with at least one explicit change.
- A backend probe requires positive timing, a port, a retry count and
  exactly one protocol configuration. HTTP(S) probes accept only GET,
  HEAD or OPTIONS with an origin-form path. Queue and transient delays use
  positive protobuf seconds; other timeouts are milliseconds. Review all
  origin addresses, DNS ownership and network reachability independently.
  Configured destinations are never contacted by this SDK.
- Review ACL priorities and exact match/action combinations. Reject empty
  predicates, invalid redirects, null subnet/filter entries and duplicate
  replacement indices. Single IPs are allowed; a CIDR must specify the
  network address with no host bits set. Regular expressions remain inert, bounded data,
  not locally evaluated patterns. For route creation and replacement pass
  `.routes(&snapshot)` with `LbRoutes`: current frontend and backend IDs,
  each observed parent LB, the frontend protocol and all observed route
  IDs with their generated `RouteMatchInput` records. Include the old row
  on update. This conservative policy rejects mixed host/path selectors
  on the same frontend, overlapping prefixes or domain rules, ambiguous
  escaped prefixes and snapshots above 256 routes. Re-read all pages after
  changes; update responses cannot prove the frontend association on their
  own because only the route ID is in the request path.
- Review notification recipient ownership before subscribing. Writes accept
  a single email or HTTPS webhook with a DNS name. This is a syntax check,
  not verification of DNS resolution, ownership or callback delivery.
- A custom upload borrows the same caller-controlled PEM input for review
  and submission. At most 256 KiB, 1-16 certificate blocks, exactly one
  unencrypted PKCS#8, RSA or EC private-key block, quartet-aligned Base64
  lines up to 128 bytes. Validate trust, key pairing, names and validity
  separately. No DER is decoded or copied here. Prepared wire storage is
  sanitized on drop; the caller must clear its source, any inspection
  copies and independently held material. Never log the body or webhook.

### Delivery and reconciliation

Check `Operation::RISK` and prepare the corresponding explicit `Decision`.
After authorization, use one of the blocking, Send async or local async
execution methods. Public JSON successes use 200. Resource deletions,
`ReleaseIp`, `MoveRegionalIpamIP` and `DetachPrivateNetwork` return empty
204; `RemoveBackendServers` and `UnsubscribeFromLb` return JSON instead.
A checked response is not proof of convergence. Confirm pending state,
addresses, membership, listener routes and certificate status via fresh reads.

Retain the dispatch on cancellation. A possibly sent change needs independent
observation before `reconcile`; record partial application explicitly.
A successful HTTP response rejected by the product decoder is still a
received response, not evidence of non-delivery. Inspect remote state even
when the dispatch already records checked delivery. Do not replay a spent
dispatch. Any further change requires a fresh review and permit.

## Offline verification

Run `cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib control::api::tests::lb -- --nocapture`
after generation. The mock exchanges check request targets, query ordering,
body presence, selected success representation, protected decoding and all
three execution modes. Negative fixtures include conflicting parents, missing
sensitive intent, misrouted identities and malformed observations.
