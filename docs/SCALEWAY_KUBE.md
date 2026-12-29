# Scaleway Kubernetes (C42)

Enable `cloud-sdk-scaleway/control`. Use the [typed control client](SCALEWAY_CONTROL.md)
with `control::k8s::v1::api`. These are **Scaleway managed-service** requests,
not calls to a Kubernetes API server. No kubeconfig is loaded from disk, no
native client is started and no returned URL becomes a trusted endpoint.

The [pinned inventory](../provider-drift/scaleway/inventory.json) covers 34
operations on `https://api.scaleway.com/k8s/v1/regions/{region}`. The
[official v1 schema](https://www.scaleway.com/en/developers/api/kubernetes/v1/schema.yml)
(snapshot `v1.9516.0`, SHA-256 `0b4aa5f607e8de24563d028688efd893473fb195e6add15c1be735b8e951347f`)
defines the routes and models. The [pinned SDK source](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/k8s/v1/k8s_sdk.go)
supplements field shapes, including binary pool user data. It is not a transport.
Use an explicit `Region` (Paris, Amsterdam, Warsaw or Milan per the operations,
not an inferred region from the overview). Check current regional availability.

## Scope and preparation

- `ListClusterTypes`, `ListVersions` and `GetVersion` discover catalog data.
  The two public lists can return an empty `srn`; only `ListClusterTypes`
  can also echo an empty `region`. These strings are unavailable metadata,
  not identities. The route stays fixed and nonempty references must match.
  No such exception applies to `GetVersion` or cluster-specific listings.

  `ListClusters` needs `project_id` matching project scope or `organization_id`
  with organization-only scope. `GetCluster` needs a project. Use
  `Intent::default().sensitive()` for cluster data, node diagnostics, pool
  metadata, access rules and files.
- For other operations pass `Intent::kubernetes(&review)`. Construct a fresh
  `KubeReview::new::<Operation>(project, region, Some(cluster))`, or `None` for
  `CreateCluster`. Obtain each observation independently of the proposed change.
  Changing product approval replaces previous evidence. Matching IDs do not
  prove ownership or IAM authority. Verify the parent even for paths containing
  only a child UUID. File responses and some list entries lack parent IDs.
- Use `page` starting at 1 and `page_size` of 1 through 100 for `ListClusters`,
  `ListClusterTypes`, `ListClusterACLRules`, `ListNodes` and `ListPools`.
  Inspect `response.page()`, budget total requests and bytes, and keep filters
  and account stable across [pages](SCALEWAY_PAGINATION.md). Do not use the
  first page to infer all dependencies. Other lists have no paging controls.
- `prepare` checks scope, explicit settings and policy before any dispatch.
  Check the prepared method, target and bytes privately. A review does **not**
  authorize a mutation. Separately check fresh remote state, exact cost,
  outstanding commitments and recovery plans before the single-use
  `review` / `authorize` step. No automatic retries or side requests occur.

## Kubeconfig and user data

Use `redacted=true` explicitly. Omitting it is treated as requesting the
legacy token. The `kubeconfig(include_token, vpc)` acknowledgment must match
both choices; an omitted endpoint means public. Prefer the VPC endpoint
when available. Even a redacted file may contain sensitive data.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, KubeReview, k8s::v1::api::GetClusterKubeConfig,
};
use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    .map_err(|_| ContractError::Value)?;
let cluster = ResourceId::new("33333333-3333-4333-8333-333333333333")
    .map_err(|_| ContractError::Value)?;
let review = KubeReview::new::<GetClusterKubeConfig>(project, Region::FrPar, Some(cluster))
    .kubeconfig(false, true);
let intent = Intent::default().sensitive().kubernetes(&review);
let request = GetClusterKubeConfig::request(cluster.as_str())?
    .with(GetClusterKubeConfig::REDACTED, true)?
    .with(GetClusterKubeConfig::ENDPOINT, "vpc")?;

fn length(reply: &ControlResponse<GetClusterKubeConfig>, buf: &mut [u8])
    -> Result<usize, ContractError>
{
    reply.with_kubeconfig(buf, str::len)
}
# let _ = (intent, request, length);
# Ok::<(), ContractError>(())
```

`GetClusterKubeConfig` and `GetUserData` return JSON `File` objects with
standard Base64 content, not the optional direct-download representation.
`with_kubeconfig` checks UTF-8, nonblank text and no NUL before calling
the reader. `with_pool_user_data` allows arbitrary bytes. Both cap decoded
content at 1 MiB and clear the caller's full scratch buffer on return,
including failures. Do not retain copies, log request targets, treat file
metadata as a path or execute embedded configuration. YAML semantics, trust
anchors and endpoint selection remain the application's responsibility.

Use `.pool(pool)` for `ListUserData` (key summaries only), additionally
`.user_data_key(key)` for `GetUserData`. For writes use `.provision_user_data()`
and pass bytes, not pre-encoded text. The 1 MiB budget applies to all user
data in a proposed pool. Clear any application-owned originals independently.
`ResetClusterAdminToken` requires `.disruption().revoke_admin()`. It revokes
existing access and returns 204, not a new token. Plan secure redistribution.

## Clusters and pools

Consult `ListClusterAvailableTypes` and `ListClusterAvailableVersions` for an
existing cluster. Verify capacity, pricing, available CNI and supported
settings before recording `.offer(name, max_nodes, reserved)` and
`.release(version, cni)`. Names, capacities and versions below are fixtures,
not a recommendation or a current availability statement.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, KubePool, KubeReview, k8s::v1::api::{CreatePool, CreatePoolFields},
};
use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    .map_err(|_| ContractError::Value)?;
let cluster = ResourceId::new("33333333-3333-4333-8333-333333333333")
    .map_err(|_| ContractError::Value)?;
let shapes = [KubePool::new(Zone::FrPar1, "DEV1-M", 3).autoscaling(2, 7)];
let review = KubeReview::new::<CreatePool>(project, Region::FrPar, Some(cluster))
    .offer("kapsule", 150, 4)
    .release("1.31.2", "cilium")
    .pools(&shapes);
let intent = Intent::default().sensitive().kubernetes(&review);
let request = CreatePool::request(CreatePoolFields {
    cluster_id: cluster.as_str(), name: "workers", node_type: "DEV1-M",
    autoscaling: true, size: 3, autohealing: true, zone: "fr-par-1",
    public_ip_disabled: false,
})?.with(CreatePool::MIN_SIZE, 2)?.with(CreatePool::MAX_SIZE, 7)?;
# let _ = (intent, request);
# Ok::<(), ContractError>(())
```

- `CreateCluster` uses `None` for the cluster ID, an explicit project selector
  (or default-project organization), `.offer(..., 0)`, `.release(...)`,
  `.network(id)` for the immutable Private Network and `.pools(...)` in request
  order. The network is required for new Kapsule clusters and forbidden for
  Kosmos. Specify the zone even for inline pools. Check [private networking](https://www.scaleway.com/en/docs/kubernetes/networking/secure-cluster-with-private-network/)
  before creation. Explicit IPv4 pod and service ranges must be aligned private
  or shared space, disjoint, at least /16 and /24 in size respectively. An
  explicit DNS IP must be usable inside the selected service block.
- [Kapsule and Kosmos](https://www.scaleway.com/en/docs/kubernetes/reference-content/understanding-differences-kapsule-kosmos/)
  have different networking. Use `kapsule` with `cilium`, `cilium_native` or
  `calico`, and `multicloud` with `kilo` (including `-dedicated-4`, `-8` or
  `-16` variants). `none` needs `.unmanaged_cni()` after support approval.
  Cross-region and `external` pools require a reviewed multicloud offer,
  including on reads. External nodes cannot enable managed healing or scaling.
- `UpdateCluster` and `UpdatePool` take non-empty patches. Use `.disruption()`.
  `.control_settings()` is needed for autoscaler, auto-upgrade, admission,
  feature gates, OIDC or API server SAN changes. Supply UTC maintenance hours
  from 0 to 23, logging levels 0 to 4, utilization from 0 to 1 and explicit
  duration units. Inspect the complete effective configuration after a change.
  `SetClusterType` uses the target offer, reservations for **all** pools and
  the existing release and CNI, with disruption approval.
- For `CreatePool` and `UpdatePool` supply the cluster release and offer,
  peak reservations of **other** pools and one `KubePool` with desired
  post-change size, autoscaling range and upgrade policy. Count maximum size
  plus surge against the offer and the [500-node ceiling](https://www.scaleway.com/en/developers/api/kubernetes/clusters).
  Check quota and availability yourself. Use `.placement(id)` after checking
  zone and remaining group slots (20-node ceiling), `.security_group(id)` for
  firewall dependencies, and `.storage(kind, bytes)` for explicit disks.
  New pools cannot use legacy `b_ssd`. A pool-specific `.network(id)` requires
  a cluster network in the same VPC. `.private_only()` requires working Public
  Gateway access; independently verify routing and firewall rules.
- `.kubelet_overrides()` records review of experimental arguments. Pool
  termination grace is a protobuf duration up to `3600s`; forced termination
  can override workload disruption budgets. `SetPoolLabels`, `SetPoolTaints`
  and `SetPoolStartupTaints` require `.pool(id).disruption().replace_all()`.
  Use an explicit empty collection only to clear the entire setting.
  Startup taints are distinct from reconciled taints. No implicit null
  deletions. Product input arrays and dictionaries are capped at 256 entries.

## Access and disruption

Read `ListClusterACLRules` completely and retain independent recovery access.
Check the cluster supports ACLs before a change. `AddClusterACLRules` and
`SetClusterACLRules` require `.rules(&[KubeAcl::Subnet("192.0.2.0/24")])` or
other exact ordered entries. The latter also requires `.disruption().replace_all()`.
`.broad_access()` is separate for `KubeAcl::ScalewayRanges`, all addresses
(including split prefixes) or clearing the set. The prefix-size check errs on
the side of caution with overlapping submissions. It does not merge additions
with remote rules. `DeleteACLRule` uses `.acl(id).disruption()` and returns
204 with no replacement rule. Re-read all pages after any change.

Use `ListPools`, `GetPool`, `ListNodes` and `GetNode` to establish membership.
Bind `.pool(id)` for pool paths and the optional node list filter. For node
paths always bind `.pool(pool).node(node)`. Check capacity to drain, reschedule
and recover local data before `RebootNode`, `ReplaceNode`, `DeleteNode`,
`DeletePool` or `DeleteCluster`. Each requires `.disruption()`. Confirm
`.skip_drain()` separately for `skip_drain=true`; the API currently documents
this flag as inactive. Confirm `.additional_resources()` to delete associated
Load Balancers and Block Volumes. Otherwise inventory any remaining charges.

## Upgrades and observation

[Upgrades](https://www.scaleway.com/en/docs/kubernetes/how-to/upgrade-kubernetes-version/)
can partially complete. For `UpgradeCluster` record the observed current release
and pool choice with `.upgrade(current, include_pools)`, plus
`.release(target, cni).disruption()`. Use an offered higher patch or the next
minor, not a downgrade or skipped minor. For `UpgradePool` bind the pool, set
`.upgrade(pool_version, false)` and use the exact current cluster release as
target. Check version skew and current cluster-specific availability first.
Both automatic and single-pool upgrades require `.offer(...)` and `.pools(...)`
including the surge budget for every affected pool. For automatic upgrades
include all pools and zero other reservations. For external Kosmos nodes
use a control-plane-only operation and plan manual node upgrades.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, KubeState, View, k8s::v1::api::{Cluster, Pool},
};
use cloud_sdk_scaleway::identity::ResourceId;
use cloud_sdk_scaleway::workflow::TaskState;

fn observe(cluster: ResourceId<'_>, target: &str, control: &View<'_, Cluster>,
           expected: &[ResourceId<'_>], pools: &[View<'_, Pool>])
    -> Result<TaskState, ContractError>
{
    let observed = KubeState::rollout(cluster, target, control, expected, pools)?;
    Ok(observed.task(false))
}
```

Supply each independently expected pool exactly once. Use empty slices only
for a control-plane-only operation. A ready pool still on the previous release
keeps the rollout pending. A warning or non-empty error stops it. For separate
resource observations use `KubeState::cluster`, `::pool` or `::node`.
`task(true)` requires explicit deletion; do not infer deletion from a missing
GET. Feed checked observations to a scoped `TaskWaiter` with a finite request
and time budget. Handle locked, intervention and unknown states explicitly.
After cancellation, timeout or partial success, reconcile all resources before
preparing a new plan. Never replay a possibly sent action.

Offline verification: `cargo test -p cloud-sdk-scaleway --features control
control::api::tests::kube`. The checked fixtures exercise each operation in
blocking, Send async and local async modes. They do not prove availability,
permissions or outcomes on a live account.
