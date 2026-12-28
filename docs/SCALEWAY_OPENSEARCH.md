# Scaleway Cloud Essentials for OpenSearch

Enable [typed control](SCALEWAY_CONTROL.md). The [pinned management schema](https://www.scaleway.com/en/developers/api/cloud-essentials-for-opensearch/v1alpha1/schema.yml)
exposes 15 operations under `control::searchdb::v1alpha1::api`. It labels
the service Public Beta. Keep the `v1alpha1` identity even if the product
label changes. The control authority is `api.scaleway.com`, not the
deployment itself. All 15 routes use `/searchdb/v1alpha1/regions/fr-par`;
no other region, zone, global route or automatic fallback is admitted.

## Scope and delivery

Use `control::opensearch::OpenSearchReview::for_operation::<O>` for the
exact operation, account, region and independently selected deployment UUID.
Use `None` for catalog reads, listing deployments and creation. Specify
the parent even for endpoint deletion, which sends only the endpoint ID.
Supply `.current(&view)` from a fresh matching deployment for mutations
of existing resources. An observation does not lock a resource. Recheck
remote state, authority, IAM permissions and quota before dispatch.

```rust
use cloud_sdk_scaleway::control::{
    Intent, Operation, opensearch::OpenSearchReview,
    searchdb::v1alpha1::api::ListDeployments as List,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, ProjectId, Region};

let id = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let route = List::route(Locality::Regional(Region::FrPar))?;
let request = List::request()?.with(List::PROJECT_ID, id.as_str())?
    .with(List::PAGE, 1)?.with(List::PAGE_SIZE, 20)?;
let review = OpenSearchReview::for_operation::<List>(
    AccountScope::Project(id), Region::FrPar, None);
let intent = Intent::default().opensearch(&review);
# let _ = (route, request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

`Intent::opensearch` replaces any prior product approval. The additional
`sensitive()` opt-in is required for CreateDeployment, ListUsers, CreateUser,
UpdateUser and DownloadDeploymentCertificateAuthority. Use the existing
[control client](SCALEWAY_CONTROL_EXECUTION.md) in blocking, Send async
or local async mode. A mutation requires a separate [decision and permit](SCALEWAY_WORKFLOWS.md)
on the exact inspected wire plan. No implicit retry, redirect, next page,
poll, credential lookup, rollback or destructive cleanup occurs.

| Operations | Method and review |
| --- | --- |
| ListNodeTypes, ListVersions | GET catalog. Check the returned region, availability, type, quotas and release lifecycle before use. |
| ListDeployments, GetDeployment | GET inventory. Lists require the bound project selector, or the organization selector for an organization-only inventory. |
| CreateDeployment | POST `Create` plus billable approval. Explicit administrative credentials, capacity and network exposure. |
| UpdateDeployment | PATCH `Edit`. Bind the exact new name and/or replacement tags. Omission preserves a field; `[]` clears tags. Do not send ambiguous null changes. |
| UpgradeDeployment | POST `Upgrade` with billable destructive approval. Increase one dimension: node count or bytes per node. |
| DeleteDeployment | DELETE `Delete` with destructive approval and independent name confirmation. Reconcile data loss, backups and charges. |
| CreateEndpoint, DeleteEndpoint | POST billable `AddEndpoint` or DELETE destructive `RemoveEndpoint`. Removing a route can interrupt access. |
| ListUsers, CreateUser | GET protected inventory or POST `AddUser`. Bind username and deployment separately. |
| UpdateUser, DeleteUser | PATCH destructive `RotatePassword` or DELETE destructive `RemoveUser`. Check retained access independently. |
| DownloadDeploymentCertificateAuthority | GET protected CA file, not raw PEM transport. |

All successes are HTTP 200 JSON except DeleteEndpoint and DeleteUser,
which return empty HTTP 204. Lists use [one-based pagination](SCALEWAY_PAGINATION.md)
with up to 100 rows and body totals. Matching any requested tag suffices
for ListDeployments. IDs, SRNs, selectors, parentage and returned regions
are checked per item. Limits include 50 distinct tags, 128 bytes per
identifier or tag and 16 service descriptions per endpoint.


## Capacity and reconciliation

[Creation](https://www.scaleway.com/en/docs/opensearch/how-to/create-opensearch-deployment/)
requires at least one network choice and storage **per node**. Select
standalone or high availability and verify the topology independently;
the API specifies a node count, not a separate HA switch. Prefer
`node_count`. Deprecated `node_amount` is accepted alone on input and
as a fallback on output; conflicting observations fail. Send an explicit
count rather than inferring it from the quickstart's inconsistent example.

`OpenSearchCapacity` combines typed observations with an independent
selection, trusted time and project limits. Reject disabled, expired,
unavailable or unknown offers. Beta node types and releases require
`allow_beta`. A future version string may be observed; provisioning needs
a matching enabled catalog version in the schema's major.minor form.
Only `sbs_5k` and `sbs_15k` can currently be selected. Check the advertised
minimum, maximum and increment and the checked product of final node
count and per-node size. These checks do not quote a price or reserve stock.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, View,
    opensearch::{OpenSearchCapacity, OpenSearchChange, OpenSearchReview},
    searchdb::v1alpha1::api::{Deployment, NodeType, UpgradeDeployment as Upgrade, Version},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region};
use cloud_sdk_scaleway::wire::scalar::Timestamp;

fn review_growth(
    account: AccountScope<'_>, deployment_id: &str, current: View<'_, Deployment>,
    node: View<'_, NodeType>, release: View<'_, Version>, now: Timestamp,
) -> Result<(), ContractError> {
    let target = OpenSearchCapacity {
        node: &node, node_type: "SEARCHDB-DEDICATED-2C-8G",
        release: &release, version: "2.0", now, allow_beta: false,
        storage: "sbs_5k", bytes_per_node: 5_000_000_000,
        nodes: 3, max_nodes: 3, max_bytes: 15_000_000_000,
    };
    let review = OpenSearchReview::for_operation::<Upgrade>(
        account, Region::FrPar, Some(deployment_id))
        .current(&current).change(OpenSearchChange::Upgrade(&target));
    let request = Upgrade::request(deployment_id)?.with(Upgrade::NODE_COUNT, target.nodes)?;
    let intent = Intent::default().opensearch(&review);
    // Inspect the exact change and obtain a billable destructive permit here.
    # let _ = (request, intent);
    Ok(())
}
```

The illustrative selection is not a claim of current stock or release
availability. Use `opensearch_state()` on fresh GetDeployment views with
a bounded waiter. Creating, initializing and upgrading are nonterminal;
errors fail, and unknown states, unrecognized version or storage formats,
and incomplete service lists are unresolved. Metadata edits and capacity
changes cannot silently change endpoint membership or exposure.
Ready is not proof of a particular change or of engine health. Compare the
fresh observations to the intended node count, size, version, endpoints
and user access. On partial or uncertain delivery, reconcile before
authorizing another operation. Never replay a billable order automatically.


## Credentials and CA

The initial user has administrative access. Deployment usernames are
distinct from IAM identities. Verify actual privileges before creating or
rotating accounts and confirm that another working access path remains
before deletion. A retained username is not evidence of access rights.
The local password floor is 12 characters with a 256-byte cap; reject
control characters. This is not a statement of the engine password policy.
Supply secrets through protected storage. Do not log identifiers, URL
observations, payloads, scratch space or credential material.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, View, opensearch::{OpenSearchChange, OpenSearchReview, with_password},
    searchdb::v1alpha1::api::{Deployment, UpdateUser},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region};

fn rotate(
    account: AccountScope<'_>, id: &str, user: &str, current: View<'_, Deployment>,
    password: &mut [u8],
) -> Result<(), ContractError> {
    let review = OpenSearchReview::for_operation::<UpdateUser>(
        account, Region::FrPar, Some(id))
        .current(&current).change(OpenSearchChange::RotatePassword(user));
    let intent = Intent::default().opensearch(&review).sensitive();
    with_password(password, |text| -> Result<(), ContractError> {
        let request = UpdateUser::request(id, user, text)?;
        // Keep preparation, inspection and blocking execution in this scope.
        # let _ = (request, intent);
        Ok(())
    })?
}
```

For Send or local async work, keep a caller-owned `SecretBuffer` alive
through completion or cancellation. The caller must clear copies elsewhere.
User request paths percent-encode `$`. SearchDB deployment user SRNs retain
the literal `$` from the pinned username pattern. This exception is limited
to SearchDB and RabbitMQ deployment users, with no percent-decoding.
Do not skip SRN checks on a malformed or unsupported reply.

`DownloadDeploymentCertificateAuthority` returns a scoped JSON file.
The schema contains no guaranteed parent echo. Select the deployment
independently and check the trust anchor externally. Use
`response.data()?.with_opensearch_ca(&mut scratch, inspect)?` to decode
at most 256 KiB of encoded content. The buffer is cleared after the callback
or on failure. No file is written. The SDK does not parse X.509, install
roots or validate a certificate chain.


## Network and protocol handoff

The [Private Network guide](https://www.scaleway.com/en/docs/opensearch/how-to/use-private-networks/)
allows one DHCP-enabled Private Network; VPC routing and peering are not
supported for this attachment. Check the project's regional network,
actual reachability and access policy independently. `OpenSearchAccess::Public`
is deliberate Internet exposure. SearchDB offers **no provider ACL
operation or CIDR field** in this contract. Do not treat an endpoint,
VPC ACL or API permission as an engine allowlist. Inspect external network
controls separately. Never silently introduce a public endpoint on failure.

The shared control transport never connects to a returned service URL or
uses deprecated `dns_record` for dispatch. Compare a ready observation to
an independent selection, including the exact service, TLS port, endpoint
UUID and HTTPS URL. Keep API and dashboard addresses distinct.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, View, opensearch::OpenSearchService,
    searchdb::v1alpha1::api::Deployment,
};

fn compare(
    deployment: View<'_, Deployment>, trusted: OpenSearchService<'_>,
) -> Result<(), ContractError> {
    deployment.check_opensearch_service(trusted)?;
    // Only the independently trusted configuration is suitable for a client.
    Ok(())
}
```

Scaleway's [connection guide](https://www.scaleway.com/en/docs/opensearch/how-to/connect-to-opensearch-deployment/)
uses `GET /_cluster/health` as an example on the deployment API endpoint.
That is the [upstream OpenSearch Cluster Health API](https://docs.opensearch.org/latest/api-reference/cluster-api/cluster-health/),
not a Scaleway management operation or a provider-specific compatibility
contract. Use a separate OpenSearch client for engine health, queries,
index operations, access policies and Dashboards. Verify the TLS chain
and hostname, use deployment credentials only, and never forward
`X-Auth-Token`. No native client or upstream REST surface is implemented
or promised by this checkpoint.
