# Scaleway Cloud Essentials for RabbitMQ

Enable [typed control](SCALEWAY_CONTROL.md). C57 covers the 15
[MessageQ v1alpha1](https://www.scaleway.com/en/developers/api/messageq/v1alpha1/schema.yml)
operations in `control::messageq::v1alpha1::api`. The pinned schema and
[locked SDK declarations](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/messageq/v1alpha1/messageq_sdk.go)
agree on `https://api.scaleway.com/messageq/v1alpha1/regions/fr-par`.
No other region or automatic migration is enabled. No third-party SDK
runs at request time.

## Select the operation

```rust
use cloud_sdk_scaleway::control::{
    Intent, Operation, messageq::v1alpha1::api::ListDeployments as List,
    rabbitmq::RabbitMqReview,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, ProjectId, Region};

let id = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let route = List::route(Locality::Regional(Region::FrPar))?;
let request = List::request()?.with(List::PROJECT_ID, id.as_str())?
    .with(List::PAGE, 1)?.with(List::PAGE_SIZE, 20)?;
let review = RabbitMqReview::for_operation::<List>(
    AccountScope::Project(id), Region::FrPar, None);
let intent = Intent::default().rabbitmq(&review);
# let _ = (route, request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

`Intent::rabbitmq` replaces prior product approval. Its review names
the exact operation, region, account, and deployment UUID. Use `None` for
catalogs, ListDeployments and CreateDeployment. Even DeleteEndpoint needs
a deployment ID in the review: only its endpoint ID goes on the wire.
Bind at least the project except for regional catalogs and organization
inventory. With both IDs bound, both must agree when echoed. Use fresh
`.current(&view)` evidence from the matching deployment for mutations of
existing resources, ListUsers and CA download. This is not a remote lock.

| Operation | Wire | Review beyond normal scope |
| --- | --- | --- |
| ListNodeTypes, ListVersions | GET | Regional catalog, no implied availability |
| ListDeployments, GetDeployment | GET | List by bound project, or by organization for organization-only inventory |
| CreateDeployment | POST | Sensitive, billable `Create` including initial administrator |
| UpdateDeployment | PATCH | `Edit` the specified name or replacement tag set, or both |
| UpgradeDeployment | POST | Billable destructive `Upgrade` of one capacity dimension |
| DeleteDeployment | DELETE | Destructive `Delete` with independently confirmed name |
| CreateEndpoint | POST | Billable `AddEndpoint` for one more network |
| DeleteEndpoint | DELETE | Destructive `RemoveEndpoint` with another usable broker endpoint retained |
| ListUsers | GET | Sensitive, matching parent |
| CreateUser | POST | Sensitive `AddUser` |
| UpdateUser | PATCH | Sensitive destructive `RotatePassword` |
| DeleteUser | DELETE | Destructive `RemoveUser` with another observed user retained |
| DownloadDeploymentCertificateAuthority | GET | Sensitive, matching parent |

Sensitive operations require `.sensitive()`. DeleteUser and DeleteEndpoint
expect empty 204 replies. All other successes are 200 JSON, including
DeleteDeployment. Lists use `page` starting at 1, `page_size` from 1 to 100,
and `total_count`. Keep filters fixed on subsequent requests, bound page
count and bytes, and reject stalled progress. Deployment name matching is
by substring; repeated tags match any selected tag. A page is not a
complete or atomic inventory.

## Capacity and access

Use the generated `CreateDeploymentFields`. The schema quickstart's
`node_amount` is **not** a supported alias: the operation schema, response
model and SDK use `node_count`. The SDK supplement resolves PATCH tags as
a nullable string array and file content as Base64 bytes. Constructor
requirements are deliberately explicit even where source fields are
nullable. Omit unchanged metadata. `tags: []` clears all tags. Null
changes, implicit initial credentials and implicit public access are
not admitted.

Supply `RabbitMqCapacity` from independently selected `View<NodeType>`
and `View<Version>` entries. Review node pricing, version support at
the supplied time, beta status, topology, stock, quota and storage
limits. The local policy permits known available or low stock, enabled
types and releases, explicitly accepted beta offers and an unexpired
release. Check the per-node min/max and chunk for `sbs_5k` or `sbs_15k`,
then the final node count and checked aggregate bytes against the
reviewed ceilings. An upgrade can only increase the count **or** the
volume bytes per node. The catalog does not quote a price or guarantee
that a particular topology is available.

The [creation guide](https://www.scaleway.com/en/docs/rabbitmq/how-to/create-rabbitmq-deployment/)
requires at least one endpoint, permits at most one public and one
private endpoint, and requires DHCP for private attachment. Review
`RabbitMqAccess::Public` as Internet exposure. For private access,
independently verify the Private Network UUID, project, region and DHCP.
Deleting an endpoint requires its exact observed UUID and exposure.
A metadata update or capacity upgrade must not publish the deployment
or move it to another network.

## Protected credentials

The initial user has administrative access. Verify privileges externally:
the User response supplies identity, not effective permissions or
passwords. Password changes may interrupt clients. Verify independent
access before deleting a user. The SDK checks a distinct retained user
in the same deployment, not that user's privileges.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, View, messageq::v1alpha1::api::{Deployment, UpdateUser},
    rabbitmq::{RabbitMqReview, RabbitMqChange, with_password},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region};

fn rotate(
    account: AccountScope<'_>, id: &str, user: &str,
    current: View<'_, Deployment>, password: &mut [u8],
) -> Result<(), ContractError> {
    let choice = RabbitMqReview::for_operation::<UpdateUser>(
        account, Region::FrPar, Some(id))
        .current(&current).change(RabbitMqChange::RotatePassword(user));
    let intent = Intent::default().rabbitmq(&choice).sensitive();
    with_password(password, |value| -> Result<(), ContractError> {
        let request = UpdateUser::request(id, user, value)?;
        // Keep preparation, inspection and blocking dispatch in this scope.
        # let _ = (request, intent);
        Ok(())
    })?
}
```

`with_password` clears its input on exit, including validation failure.
For async dispatch, retain a caller-owned `SecretBuffer` until completion
or cancellation. Do not log request inspections or copies. Local input
limits include 12 or more non-control characters in a nonblank password
of at most 256 UTF-8 bytes, 128 bytes per identifier or tag and at most
50 distinct tags. The username grammar admits `$`, encoded as `%24` in
paths; a deployment user SRN preserves the literal `$` instead.
An unsupported SRN causes a decode error, never a fallback to weaker binding.

Use `response.data()?.with_rabbitmq_ca(&mut scratch, inspect)?` to
inspect an untrusted CA file with up to 256 KiB of encoded content.
The scratch buffer is wiped on success or error. Never derive a filesystem
path from its name. The schema guarantees no parent echo in this document:
check the selected deployment and verify the trust anchor independently.
No X.509 validation or trust-store change occurs.

## Service handoff

The deployment's `services` are untrusted metadata. Do not follow a
URL or fall back to deprecated `dns_record`. Compare the exact name,
URL and port against the selected account, deployment, endpoint and
access type. Canonical DNS names, AMQPS with no path and HTTPS with at
most a root slash are eligible. No userinfo, vhost, queries or fragments.
A plaintext observation is never eligible for handoff or readiness.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, View, messageq::v1alpha1::api::Deployment,
    rabbitmq::RabbitMqService,
};

fn compare(
    deployment: View<'_, Deployment>, trusted: RabbitMqService<'_>,
) -> Result<(), ContractError> {
    deployment.check_rabbitmq_service(trusted)
}
```

Scaleway's [connection guide](https://www.scaleway.com/en/docs/rabbitmq/how-to/connect-to-rabbitmq-deployment/)
illustrates `GET /api/healthchecks/node` at the broker with deployment
credentials. The [upstream RabbitMQ dispatcher](https://github.com/rabbitmq/rabbitmq-server/blob/main/deps/rabbitmq_management/src/rabbit_mgmt_dispatcher.erl)
defines this [management plugin](https://www.rabbitmq.com/docs/management)
route, not a Scaleway-specific HTTP operation. C57 implements neither that
plugin nor the dashboard or AMQP client. No vhost selector or permission
map appears in the 15 contracts. Independently validate the vhost, user
authorization, hostname, port and TLS trust in the external client.
Never forward `X-Auth-Token`, send credentials over plaintext or infer
management access from broker connectivity.

## Dispatch and recovery

Use a [prepared control request](SCALEWAY_CONTROL_EXECUTION.md) in blocking,
Send async or local async mode. A product review is not an execution
permit. Inspect the exact bytes privately, verify IAM and remote
preconditions, and apply the correct [decision](SCALEWAY_WORKFLOWS.md)
and validity window. Independently approve estimated and maximum cost
for billable operations. Review backup, data-loss, interruption and
ongoing billing consequences before destructive actions.

`rabbitmq_state()` observes provisioning, not cluster health or completed
deletion. Only `ready` with understood capacity and an AMQPS service on
each endpoint can indicate success. Pending provisioning is running,
`error` is failed, and locking, deletion, unknown or incomplete observations
are not success. Bound any caller-driven polling and check the final goal.

After a timeout or cancelled attempt, retain the dispatch handle and
reconcile uncertain delivery against independent observations. A checked
HTTP success with a decode error can still mean the change took effect.
Re-list deployments before ordering again; check the ID, capacity, endpoint
membership or usernames as applicable. Listing users cannot prove which
password is active. Verify access externally before considering another
reviewed rotation. Recheck removal, retained access and charges before
cleanup. Never infer absence from a single incomplete page. No implicit
retry, redirect, credential lookup, rollback or deletion is performed.
