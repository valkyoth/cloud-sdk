# Scaleway cross-product reports

Run both [consumer recipes](../crates/cloud-sdk-scaleway/tests/recipes.rs)
offline from the workspace. They use `control`, public types and exact GET
fixtures. No credentials, HTTP runtime or provisioned resources are needed.

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --no-default-features --features control --test recipes
```

## Which Instances use this Private Network?

The blocking `fleet` recipe starts with a trusted project, VPC ID, zone and
network name. It queries [VPC v2](SCALEWAY_VPC.md) in `zone.region()`. The
name filter is a substring search, so the recipe requires exactly one exact
match across the complete result. Inside `inspect` it passes that row's ID
to [Instance v1](SCALEWAY_COMPUTE.md) as `ListServers::PRIVATE_NETWORK`.

The result counts distinct servers in **one zone**. Each server must echo a
NIC on the selected network. A second NIC does not count twice. Only the
literal state `running` contributes to the running count; other states are
not evidence that the server is stopped.

## How many IPs are unattached?

This async variant counts existing IPAM allocations across **one regional
network**, not free addresses or addresses safe to release. The offline
`unattached` recipe also breaks down the result by `IP::IS_IPV6`.

```rust
use cloud_sdk::{authentication::AsyncAuthenticatedTransport,
    transport::{BoundTransport, DeliveryClassified}};
use cloud_sdk_scaleway::{
    control::{ContractError, ControlClient, Intent, Operation, execute::WallClockTimestamp,
        ipam::v1::api::ListIPs, vpc::v2::api::{GetPrivateNetwork, PrivateNetwork}},
    identity::{AccountScope, Locality, ProjectId, Region, ResourceId},
};

async fn count_unattached<T>(
    project: ProjectId<'_>, region: Region, parent: ResourceId<'_>, network: ResourceId<'_>,
    vpc_transport: T, ipam_transport: T, now: WallClockTimestamp,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>>
where
    T: BoundTransport + AsyncAuthenticatedTransport + Sync,
    T::Error: DeliveryClassified + Send + Sync + 'static,
{
    let account = AccountScope::Project(project);
    let locality = Locality::Regional(region);
    let vpc = ControlClient::with_trusted_transport(
        GetPrivateNetwork::route(locality)?, account, vpc_transport)?;
    let ipam = ControlClient::with_trusted_transport(
        ListIPs::route(locality)?, account, ipam_transport)?;
    let (mut body, mut headers) = ([0; 16_384], [0; 1024]);
    let intent = Intent::default().sensitive();
    let lookup = GetPrivateNetwork::request(network.as_str())?;
    let reply = vpc.read_async(&lookup, intent, now, &mut body, &mut headers).await?;
    let actual = reply.data()?.get(PrivateNetwork::VPC_ID)?.required()?;
    if !actual.inspect(|id| id == parent.as_str())? {
        return Err(ContractError::Scope.into());
    }

    let query = ListIPs::request()?
        .with(ListIPs::PROJECT_ID, project.as_str())?
        .with(ListIPs::PRIVATE_NETWORK_ID, network.as_str())?
        .with(ListIPs::ATTACHED, false)?
        .with(ListIPs::PAGE, 1)?
        .with(ListIPs::PAGE_SIZE, 20)?;
    let reply = ipam.read_async(&query, intent, now, &mut body, &mut headers).await?;
    let page = reply.page().ok_or(ContractError::Missing)?;
    if page.total() != Some(u64::try_from(page.count())?) {
        return Err(ContractError::Limit.into());
    }
    Ok(page.count())
}
```

Supply trusted, independently scoped [transports](SCALEWAY_CONTROL.md).
Keep targets, raw fields and credentials out of logs. Both reports reject
partial first pages. They request at most 20 rows per call, with a 256 KiB
body buffer for the fleet report and 16 KiB for IPAM. For larger inventories
use [bounded pagination](SCALEWAY_PAGINATION.md)
before making a selection or reporting a total. Separate reads are not
an atomic snapshot or authorization to mutate anything.
