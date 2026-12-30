# Scaleway Managed Database for Redis

Enable `cloud-sdk-scaleway/control`. C48 implements the 23 management
operations in the locked [Redis v1 schema](https://www.scaleway.com/en/developers/api/managed-database-redis/v1/schema.yml)
through `control::redis::v1::api` and the [typed client](SCALEWAY_CONTROL.md).
The SDK does not implement a Redis client, run commands, or connect to a
returned IP, port or URL.

## Routes and inventory

Use `api.scaleway.com/redis/v1/zones/{zone}` with one of `fr-par-1`,
`fr-par-2`, `nl-ams-1`, `nl-ams-2`, `pl-waw-1` or `pl-waw-2`. Some prose
mentions a region, but the operation paths and enums are zonal. The C48
ledger has no regional Redis operations. A regional resource name is not
authority for one of these zonal calls. There is no implicit region-to-zone
conversion, version fallback or generic database endpoint.

`ListNodeTypes` and `ListClusterVersions` take required boolean filters
even when all are false. The node catalog supplies capacity, stock, beta and
disabled status; it is not a price quote. Ask for eligible engine versions
without including disabled, beta or deprecated versions. The returned model
does not repeat all those flags. Check release and end-of-life dates against
your own operational policy.

`ListClusters` needs `project_id` for a project-scoped client. Explicit
organization-only inventory needs `organization_id` and an organization-only
client. The cluster model returns `project_id`, not an organization membership
proof. For narrower access, always bind a project. Repeated `tags` must all
match. All three lists use `page` starting at 1, `page_size` of 1 through 100
and a body `total_count`. Use `reply.page()` and preserve scope and all filters
throughout a [bounded traversal](SCALEWAY_PAGINATION.md).

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, Operation,
    redis::v1::api::{ListClusterVersions, ListClusters, ListNodeTypes},
};
use cloud_sdk_scaleway::identity::{Locality, Zone};

let _route = ListClusters::route(Locality::Zonal(Zone::FrPar1))?;
let _nodes = ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE_SIZE, 25)?;
let _versions = ListClusterVersions::request(false, false, false)?;
let _clusters = ListClusters::request()?
    .with(ListClusters::PROJECT_ID, "11111111-1111-4111-8111-111111111111")?
    .with(ListClusters::TAGS, &["cache", "tier 2"])?
    .with(ListClusters::PAGE, 1)?
    .with(ListClusters::PAGE_SIZE, 10)?;
let _inventory_intent = Intent::default().sensitive();
# Ok::<(), ContractError>(())
```

Use `Intent::sensitive()` for all Redis operations except the node and
engine catalogs. Cluster results can contain usernames, network addresses,
settings and ACLs. Use `GetCluster` with an independently selected project,
zone and cluster ID. For follow-up operations construct
`RedisReview::for_cluster::<Operation>(&observed)` from the fresh checked
result. It already contains the cluster identity, topology, TLS state and
child associations; do not copy them into a second config. `Intent::redis`
replaces an earlier product decision. The review does not grant IAM access,
prove freshness or replace the separate execution permit.

## Create a cluster

`CreateCluster` requires the project, engine version, node type, default
username and password. This SDK also requires the exact node count to
bound cost and address requirements: 1 standalone, 2 high availability, or
3 through 6 cluster mode. Check actual availability and the full cost
independently. `RedisReview::create` binds the approved project and zone.
Supply catalog pages containing the selected version and node type. Only
available or low-stock, enabled node types are accepted. A beta node also
needs `RedisEffect::BetaNode`.

**Omitting endpoints, or supplying an empty list, exposes the cluster publicly.**
This requires `PublicEndpoint`. Default or empty ACLs for that public
endpoint also need `WidenAcl`. The same approval is required when the
submitted ACL covers all IPv4, including through several prefixes. Adding
public connectivity checks the union of the observed ACLs as well.
An explicit false or omitted `tls_enabled`
requires `AllowPlaintext`. These are local acknowledgements, never defaults
silently added to the wire. The following example explicitly chooses TLS
and one private endpoint with provider-managed IPAM. It prepares and reviews
a request without authorizing or sending it.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ControlClient, ControlResponse, Intent, RedisReview,
    execute::{Approval, Decision, PermitContext, PermitValidity, PlanCost, PlanStorage, RemoteState},
    redis::v1::api::{CreateCluster, EndpointSpec, EndpointSpecPrivateNetworkSpec as Private,
        EndpointSpecPrivateNetworkSpecIpamConfig as Ipam, ListClusterVersions, ListNodeTypes},
};
use cloud_sdk_scaleway::identity::{ProjectId, Zone};

fn private_order<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, network: &str,
    versions: &ControlResponse<ListClusterVersions>, nodes: &ControlResponse<ListNodeTypes>,
    password: &str, cost: PlanCost, remote: RemoteState,
    context: PermitContext<'_>, validity: PermitValidity,
) -> Result<(), Box<dyn core::error::Error>> {
    let review = RedisReview::create(project, Zone::FrPar1).versions(versions).nodes(nodes);
    let ipam = Ipam::object()?;
    let private = Private::object()?.with(Private::ID, network)?.with(Private::IPAM_CONFIG, &ipam)?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &private)?;
    let endpoints = [&spec];
    let order = CreateCluster::request(
        project.as_str(), "7.0.5", "RED1-micro", "cache-user", password, 3,
    )?.with(CreateCluster::NAME, "cache")?
      .with(CreateCluster::ENDPOINTS, &endpoints)?
      .with(CreateCluster::TLS_ENABLED, true)?;
    let prepared = client.prepare(&order, Intent::default().sensitive().redis(&review))?;
    let mut storage = PlanStorage::new();
    let _reviewed = prepared.review(Decision::Confirm {
        approval: Approval::BillableMutation(cost), remote, context, validity,
    }, &mut storage)?;
    Ok(())
}
```

Example names, types and versions are illustrative, not live availability.
For creation and rotation, the SDK requires 12 to 63 Unicode scalar values,
including uppercase and lowercase letters, an ASCII digit and ASCII
punctuation, with no control characters. This is a local policy based on
the [creation guide](https://www.scaleway.com/en/docs/managed-databases-for-redis/how-to/create-a-database-for-redis/),
which lists complexity under username criteria. The
[Redis v1 API reference](https://www.scaleway.com/en/developers/api/managed-database-redis/redistm-database-instance)
does not specify password bounds. Passing these checks does not guarantee
provider acceptance.

Passwords stay in caller-owned input and the protected prepared body, never
the review. Do not log request data, endpoint details, permit context or
returned files. Drop snapshots and responses promptly and clear any
application-owned credentials and copies separately.

## Lifecycle and capacity

A mutation requires a fresh `ready` observation, except that an `error`
cluster can also be explicitly deleted. Unknown states are not authority.
`UpdateCluster` accepts a nonempty PATCH of name, tags, `user_name` or
`password`. Replacing the default username or password requires
`ChangeCredentials`. Omission preserves a value. An explicit empty tag list
clears tags; null is not a documented reset. There are no separate user
management calls in this version.

`MigrateCluster` accepts **exactly one** of these changes:

- `version`: select the exact target in both the current cluster's
  `upgradable_versions` and a checked engine catalog page.
- `node_type`: supply the target catalog page with `nodes`. Use
  `previous_nodes` only when the old type is on a different page. Neither
  memory nor vCPU count may decrease and at least one must increase.
- `cluster_size`: increase the count only in existing cluster mode. A static
  private endpoint must already have enough addresses. Horizontal scaling
  does **not** renew the TLS certificate; acknowledge `ScaleWithoutRenewal`
  on a TLS cluster. Plan certificate distribution separately.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ContractError, ControlClient, ControlResponse, Intent, RedisEffect, RedisReview,
    redis::v1::api::{GetCluster, MigrateCluster},
};

fn prepare_scale<T: BoundTransport>(
    client: &ControlClient<'_, T>, observed: &ControlResponse<GetCluster>, id: &str,
) -> Result<(), ContractError> {
    let review = RedisReview::for_cluster::<MigrateCluster>(observed)
        .effects(&[RedisEffect::ScaleWithoutRenewal]);
    let change = MigrateCluster::request(id)?.with(MigrateCluster::CLUSTER_SIZE, 4)?;
    let _prepared = client.prepare(&change, Intent::default().sensitive().redis(&review))?;
    Ok(())
}
```

`DeleteCluster` is permanent and requires `DataLoss`. Confirm a separate,
tested recovery strategy beforehand. The locked Redis v1 contract exposes
no backup, snapshot or restore call. A persistence setting is not a backup,
and none of these calls guarantees recovery of cache contents.

## Access and endpoints

`GetAclRule`, `DeleteAclRule`, `GetEndpoint`, `UpdateEndpoint` and
`DeleteEndpoint` use standalone child routes without a parent ID. The
reviewed cluster must already contain the specified child ID. Compare
scoped observations before acting. An ACL read must also match its prior
network; a private endpoint read must match its network and provisioning
mode. Network and ACL configuration are not transport destinations.

`AddAclRules` adds distinct IPv4 network CIDRs with zero host bits;
`SetAclRules` replaces the full list and needs `ReplaceAcls`. A prefix not
contained in a single existing prefix requires `WidenAcl`, even when a union
of old rules could cover it. Explicitly acknowledge empty lists, removal of
the last rule and unrestricted access. Do not rely on an undocumented
allow/deny default.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ContractError, ControlClient, ControlResponse, Intent, RedisEffect, RedisReview,
    redis::v1::api::{ACLRuleSpec, GetCluster, SetAclRules},
};

// No widening approval: preparation fails unless the old ACL covers this host.
fn restrict<T: BoundTransport>(
    client: &ControlClient<'_, T>, current: &ControlResponse<GetCluster>, id: &str,
) -> Result<(), ContractError> {
    let review = RedisReview::for_cluster::<SetAclRules>(current)
        .effects(&[RedisEffect::ReplaceAcls]);
    let rule = ACLRuleSpec::object()?.with(ACLRuleSpec::IP_CIDR, "192.0.2.12/32")?;
    let rules = [&rule];
    let request = SetAclRules::request(id, &rules)?;
    let _prepared = client.prepare(&request, Intent::default().sensitive().redis(&review))?;
    Ok(())
}
```

`AddEndpoints` adds memberships. `SetEndpoints` replaces the complete set
and needs `ReplaceEndpoints`. `UpdateEndpoint` selects the network directly,
not through an `endpoints` array. Choose exactly one public object or one
private object with a network UUID and either explicit `ipam_config: {}`
or distinct static IPv4 host/prefix addresses, at least one per node.
The former asks Scaleway to allocate addresses; it does not select an
address locally. Adding a public endpoint on an existing cluster checks
the observed ACL and TLS state as well. Removing all connectivity requires
`Disconnect`. Verify all new address and port observations independently
before updating client configuration.

## Settings and observations

`AddClusterSettings` requires new setting names. `SetClusterSettings` is a
replacement and requires `ReplaceSettings`. `DeleteClusterSetting` sends the
setting name in the path with **no** request body. Bind the page containing
the current version's `available_settings`. Initialization-only options not
advertised for update cannot be overwritten or silently removed. The SDK
checks booleans, integer ranges and bounded strings, and refuses unknown
types and deprecated assignments. Confirm any nonempty provider regex
independently via `CheckedConstraints`; the SDK never executes a downloaded
expression. Known persistence or eviction changes, including omission
during replacement, require `DataLoss`. Always inspect the exact provider
settings and defaults.

`GetClusterCertificate` returns a JSON `File` with Base64 content, not a
raw transport response. The SDK checks the bounded certificate PEM envelope
and clears its temporary decode buffers. It does not validate X.509 trust,
hostnames or certificate lifetime. `RenewClusterCertificate` invalidates
the previous certificate, requires TLS and `RotateCertificate`, and returns
a cluster, **not** the new file. Fetch it separately after reconciliation.
Neither a filename nor a certificate URL grants filesystem or network access.

`GetClusterMetrics` accepts `start_at`, `end_at` and `metric_name`. Check the
exact time window and any returned scope metadata. A metric sample remains
an observed decimal, not a rounded floating-point result.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, redis::v1::api::{ClusterMetricsResponse, GetClusterMetrics, TimeSeries},
};

fn sample_count(response: &ControlResponse<GetClusterMetrics>) -> Result<usize, ContractError> {
    let series = response.data()?.get(ClusterMetricsResponse::TIMESERIES)?.required()?;
    let mut count = 0usize;
    for item in series.iter() {
        let points = item?.get(TimeSeries::POINTS)?.required()?;
        count = count.checked_add(points.len()).ok_or(ContractError::Limit)?;
    }
    Ok(count)
}
```

## Dispatch and recovery

Review the exact prepared wire request under a bounded permit with fresh
remote preconditions. Choose the [execution decision](SCALEWAY_WORKFLOWS.md)
from the operation's declared risk:

| Changes | Required approval |
| --- | --- |
| Create cluster, add endpoints | `BillableMutation` |
| Migrate cluster, set endpoints, update endpoint | `BillableDestructive` |
| Add ACL rules, add settings | `Mutation` |
| Other changes, including every DELETE and certificate renewal | `Destructive` |

Use an independently reviewed `PlanCost` for the entire billable change.
The ceiling is local permit evidence, not a server-side spending limit.
Authorize once. The blocking, Send async and local async dispatch methods
use the same contract. No operation runs merely by building the request.

Every success here is JSON HTTP 200. DELETE returns the cluster, including
for ACL, endpoint and setting removal. A successful response can still
indicate an in-progress or error state. For malformed or partial results,
including a response that has not yet converged to a requested change,
treat `CallError::Decode` as **after delivery**. A cancelled async attempt
can also be possibly sent even when the future was not polled. Retain the
handle; reconcile uncertain delivery with independent observations. Check
current membership, capacity, credentials and billing before making a new
decision. Never automatically retry a partial write or rotation.

The product checks cap tags and upgrade versions at 128 each, ACLs and
settings at 256 each, endpoints at 32, addresses at 64 per endpoint, metric
series at 256 with 16,384 total points, and certificate content at 131,072
encoded bytes. These are local safety limits, not service quotas. The common
decoder, traversal budget and caller response buffers may impose tighter
limits. The offline `control::api::tests::redis` fixtures exercise the 23
ledger identities in all three modes without contacting live resources.
