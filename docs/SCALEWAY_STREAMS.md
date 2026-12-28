# Scaleway Kafka and NATS control planes (C52)

Enable `cloud-sdk-scaleway/control`. Use the existing [typed control client](SCALEWAY_CONTROL.md)
with a trusted account and region. No native broker client, subjects, consumer
offsets, topics or JetStream administration are implemented. The SDK never
connects to returned broker addresses. SQS, SNS and Console are separate APIs.

The [pinned inventory](../provider-drift/scaleway/inventory.json) (build
`v1.9503.0`) and [control contracts](../provider-drift/scaleway/contracts.jsonl)
select these two namespaces on `https://api.scaleway.com`:

- [Kafka v1alpha1](https://www.scaleway.com/en/developers/api/clusters-for-kafka/v1alpha1/schema.yml):
  13 operations in `control::kafka::v1alpha1::api`, Paris only. Schema SHA-256
  `a2d7b083e02db9a7635ce7486cbca9240c4b405d08e374ca1decd91d00ad27f7`.
- [NATS v1beta1](https://www.scaleway.com/en/developers/api/messaging-and-queuing/nats/v1beta1/schema.yml):
  9 operations in `control::mnq::v1beta1::nats`, Paris and Amsterdam. Schema
  SHA-256 `0256529ebdd0685b3ab1286f34ecaff0f494e056b1ddcb505b63fdf86f646e60`.

The pinned [Kafka](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/kafka/v1alpha1/kafka_sdk.go)
and [NATS](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/mnq/v1beta1/mnq_sdk.go)
sources inform projection, not transmission. A Kafka CA is a standard Base64
`File`. The similarly named NATS model contains **literal text**.

## Authorization

- For `ListNodeTypes` and `ListVersions` use `Intent::default()`. These reads
  still use the authenticated control plane. For every other operation use
  `Intent::default().sensitive().streams(&review)`. Supply a separate
  `StreamReview::new::<Operation>(scope, region, action)` for each request.
  Another product approval replaces it. Use a project scope (optionally with
  organization) that matches the client's verified account. Check IAM and
  parent ownership independently: a UUID, SRN or URL does not establish access.
- Use `StreamAction::Inventory` and a matching `project_id` for `ListClusters`
  and `ListNatsAccounts`. Filter `ListNatsCredentials` by **both** project and
  account. For paginated operations use `page` starting at 1 and `page_size`
  from 1 through 100. Inspect `response.page()` and budget [traversal](SCALEWAY_PAGINATION.md)
  across all pages with the same scope and filters.
- Build a typed request, then call `client.prepare(&request, intent)`. Review
  the exact change privately. Product evidence never substitutes for the
  [execution decision](SCALEWAY_WORKFLOWS.md), fresh remote preconditions,
  a price ceiling or a one-use permit. Do not log request bodies, returned
  files, targets, checksums or copied secrets. Clear your own input buffers.

## Kafka provisioning

Check the [creation constraints](https://www.scaleway.com/en/docs/clusters-for-kafka/how-to/create-cluster/)
and the actual regional catalogs. `KafkaPlan::check_catalog` compares an
observed `NodeType` and `Version` to the plan, including stock, enabled
status, volume range and increment and known end of life at a supplied
timestamp. Unknown stock is not approval. Confirm beta eligibility and price
separately. The following fixture values do not promise a live offer.

```rust
use cloud_sdk_scaleway::control::{
    Intent, kafka::v1alpha1::api::*,
    streams::{KafkaPlacement, KafkaPlan, StreamAction, StreamReview},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId};

fn provision(password: &str) -> Result<(), Box<dyn core::error::Error>> {
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
    let network = ResourceId::new("44444444-4444-4444-8444-444444444444")?;
    let networks = [network];
    let plan = KafkaPlan {
        version: "4.0.0", node_type: "KAFKA-DEV-S", brokers: 3,
        placement: KafkaPlacement::Multi, volume_type: "sbs_5k",
        bytes_per_broker: 20_000_000_000,
        volume_bounds: (10_000_000_000, 100_000_000_000, 1_000_000_000),
        storage_budget: 60_000_000_000, networks: &networks,
    };
    assert_eq!(plan.total_bytes()?, 60_000_000_000);
    let review = StreamReview::new::<CreateCluster>(
        AccountScope::Project(project), Region::FrPar,
        StreamAction::CreateKafka { name: "orders", user: "ingest.worker", plan: &plan },
    );
    let intent = Intent::default().sensitive().streams(&review);
    let details = EndpointSpecPrivateNetworkDetails::object()?
        .with(EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID, network.as_str())?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &details)?;
    let disks = CreateClusterRequestVolumeSpec::object()?
        .with(CreateClusterRequestVolumeSpec::SIZE_BYTES, 20_000_000_000)?
        .with(CreateClusterRequestVolumeSpec::TYPE_, "sbs_5k")?;
    let endpoints = [&endpoint];
    let placement = ClusterMultiAZDetailsInput::object()?;
    let request = CreateCluster::request(CreateClusterFields {
        project_id: project.as_str(), name: "orders", version: "4.0.0",
        node_amount: 3, node_type: "KAFKA-DEV-S", volume: &disks,
        endpoints: &endpoints, user_name: "ingest.worker", password,
    })?.with(CreateCluster::MULTI_AZ, &placement)?;
    let _ = (request, intent);
    Ok(())
}
```

- Select one broker in an explicit `KafkaPlacement::Single(zone)` or groups
  of three up to 30. A single broker cannot use multi-AZ. Broker count cannot
  change. Multiply capacity per broker by broker count; replication and
  retention affect actual usable capacity. The checked byte budget is not a
  monetary quote. The HTTP schema exposes cluster settings and supported
  version settings as **outputs**, not a generic setting or topic write API.
- Despite the public endpoint shape, [only private connectivity is supported](https://www.scaleway.com/en/docs/clusters-for-kafka/faq/).
  Use `CreateEndpoint` with `StreamAction::Attach` for a verified Private Network.
  `DeleteEndpoint` sends only the endpoint ID. For `Detach` pass a fresh
  ready `Cluster` view as `observed` to check membership, parent, project,
  region and the endpoint count. Set `disconnect` to true exactly when
  removing the last endpoint. Check the [regional DNS suffix](https://www.scaleway.com/en/docs/clusters-for-kafka/concepts/),
  network ID, ports and TLS trust independently. A syntactically valid
  `*.kafka.fr-par.scw.cloud` record is not proof of broker ownership.
- Use `KafkaCluster(id)` for `GetCluster`, `ListUsers` and
  `GetClusterCertificateAuthority`. `with_kafka_ca` decodes at most 256 KiB
  into scratch storage cleared on return. Do not treat metadata as a path or
  trust the CA without verification. `RenewClusterCertificateAuthority` requires
  `RenewAuthority(id)` and sends `{}`. Its 204 is not a new CA: wait for
  rotation and redistribute verified trust before retiring the old CA.
- The [single login](https://www.scaleway.com/en/docs/clusters-for-kafka/how-to/create-cluster/)
  is distinct from control credentials. Use `UpdateUser` with `RotatePassword`,
  the exact current username and a new protected value. Local policy requires
  12 to 1024 bytes with no controls; meet the provider policy independently.
  Plan client cutover; a successful reply contains metadata, not the password.

## Checked updates

`UpdateCluster` requires a fresh ready observation. Pass a checked `Cluster`
from `GetCluster` or the corresponding entry of a scoped list. Choose the
desired plan independently; review any new storage cost. Explicit changes
must increase disk size or advance the exact three-part version. Check that
the service supports that upgrade path; no automatic upgrade is implied.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, kafka::v1alpha1::api::{GetCluster, UpdateCluster},
    streams::{KafkaPlan, StreamAction, StreamReview},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region, ResourceId};

fn resize(account: AccountScope<'_>, cluster: ResourceId<'_>, target: &KafkaPlan<'_>,
          before: &ControlResponse<GetCluster>) -> Result<(), ContractError> {
    let observed = before.data()?;
    let review = StreamReview::new::<UpdateCluster>(
        account, Region::FrPar,
        StreamAction::ChangeKafka { cluster, observed: &observed, plan: target },
    );
    let intent = Intent::default().sensitive().streams(&review);
    let request = UpdateCluster::request(cluster.as_str())?
        .with(UpdateCluster::VOLUME_SIZE_BYTES, target.bytes_per_broker)?;
    let _ = (request, intent);
    Ok(())
}
```

An accepted update may still show the previous release or size. Use
`KafkaState::rollout(project, cluster, plan, &view)` with independently
identified fresh reads. A stale size or release is not success. Feed
`state.task()` into a bounded `TaskWaiter` for the rollout. Stop on errors,
unknown states or intervention. For `DeleteCluster` use `DestroyKafka(id)`
after checking dependencies, backups and data loss. Its JSON response may
report `deleting`. Verify absence separately; a missing GET alone is not
proof of deletion.

## NATS accounts and credentials

Each account isolates streams, messages and full-access credentials. Use
`CreateNatsAccount` with `CreateNats`, `GetNatsAccount` with `NatsAccount(id)`,
`UpdateNatsAccount` with `RenameNats`, and `DeleteNatsAccount` with
`DestroyNats(id)`. Confirm loss of retained messages and all account access
before deletion. Do not select an account by name alone.

`NatsStorage::total_bytes` checks planned file storage including all replicas
against the caller budget and [300 MB account limit](https://www.scaleway.com/en/developers/api/messaging-and-queuing/nats).
Each `NatsReservation` counts a finite retention bound times copies including
the original. Use an empty slice only for no planned storage.
These estimates are not HTTP fields or server-side quotas. Review actual
[retention and replication charges](https://www.scaleway.com/en/docs/nats/api-cli/nats-cli/)
before granting access. The SDK bounds reservation entries at 1024.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, mnq::v1beta1::nats::CreateNatsCredentials,
    streams::{StreamAction, StreamReview},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let account = ResourceId::new("66666666-6666-4666-8666-666666666666")?;
let review = StreamReview::new::<CreateNatsCredentials>(
    AccountScope::Project(project), Region::FrPar,
    StreamAction::GrantFullAccess { account, name: "worker-1" },
);
let intent = Intent::default().sensitive().streams(&review);
let request = CreateNatsCredentials::request(account.as_str(), "worker-1")?;

fn store_once(reply: ControlResponse<CreateNatsCredentials>, expected: ResourceId<'_>,
              store: impl FnOnce(&str) -> Result<(), ContractError>)
    -> Result<(), ContractError>
{
    reply.with_nats_credentials(expected, store)?
}
# let _ = (intent, request);
# Ok::<(), Box<dyn core::error::Error>>(())
```

1. Confirm the parent account and its region. Check the exact
   [provider NATS server URL](https://www.scaleway.com/en/developers/cli/container)
   independently before configuring a native client. The local comparison
   accepts `nats://` or `tls://` on `nats.mnq.<region>.scaleway.com` or
   `nats.mnq.<region>.scw.cloud`, port 4222 only, with no userinfo, paths or
   additional parameters. Require TLS with server verification even for a
   `nats://` spelling. No native connection is made by this SDK.
2. `ListNatsCredentials` uses `NatsAccount(id)`. `GetNatsCredentials` uses
   `NatsCredential` with both IDs. These read metadata only. The checksum is
   an opaque observation, not an authentication decision.
3. `CreateNatsCredentials` requires explicit
   [full access](https://www.scaleway.com/en/docs/nats/how-to/create-credentials/).
   Only issuance can return the one-time file. `with_nats_credentials` consumes
   the response, checks the expected account and exposes the original text
   (up to 64 KiB) in a scoped callback. Do not copy it into logs or use it
   as an SDK control-plane token. The generic typed view is also protected
   data. A callback can create a copy; store and erase it appropriately.
4. Distribute and confirm a distinct replacement within the same namespace.
   For `DeleteNatsCredentials` use `Revoke` with `observed` and `replacement`
   views from fresh metadata reads, never the issuance response. The SDK
   checks both accounts and regions and the retiring ID against the path.
   Metadata alone cannot prove project ownership or successful cutover.
   `replacement: None` means intentional removal without replacement.
   Verify the old ID is retired.

On timeout, interrupted dispatch, malformed success or loss of one-time
content, reconcile the original operation and inventory before another write.
Do not replay a possibly sent action. A lost credential cannot be recovered
from the metadata reads: identify and revoke the unused grant before issuing
another.

Offline checks: `cargo test -p cloud-sdk-scaleway --features control
control::api::tests::streams` and `python3 scripts/check_scaleway_examples.py`.
Exact-wire fixtures cover all 22 operations in blocking, Send async and
local async modes. No live permissions, pricing or availability are inferred.
