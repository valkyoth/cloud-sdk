# Scaleway Load Balancer

Use `cloud_sdk_scaleway::control::lb::v1::zoned` with the `control` feature.
The [implementation plan](scaleway-commit-plan.md) and generated route select
`/lb/v1/zones/{zone}`, not the deprecated regional SDK surface. A zone is
part of the trusted destination, never a free-form input. The examples below
construct records only; no transport or credentials are needed.

## C35: observations

All 21 reads are GET without a body. For example:

```rust
use cloud_sdk_scaleway::control::{ContractError, Intent, lb::v1::zoned::ListLbs};

fn inventory() -> Result<(), ContractError> {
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

## Offline verification

Run `cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib control::api::tests::lb -- --nocapture`
after generation. The mock exchanges check request targets, query ordering,
body presence, selected success representation, protected decoding and all
three execution modes. Negative fixtures include conflicting parents, missing
sensitive intent, misrouted identities and malformed observations.
