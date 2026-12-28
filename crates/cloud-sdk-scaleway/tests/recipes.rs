//! Read-only cross-product reports using only public APIs and offline exchanges.
#![cfg(feature = "control")]
#![forbid(unsafe_code)]

use cloud_sdk::{
    Method,
    authentication::{AsyncAuthenticatedTransport, BlockingAuthenticatedTransport},
    transport::{
        BoundTransport, DeliveryClassified, HeaderSensitivity, MediaType, RequestHeader,
        RequestHeaders, RequestTarget, ResponseHeaders,
    },
};
use cloud_sdk_scaleway::{
    control::{
        CallError, ContractError, ControlClient, ControlResponse, Intent, Observed, Operation,
        Page,
        execute::WallClockTimestamp,
        instance::v1::api::{ListServers, ListServersResponse, PrivateNIC, Server},
        instance::v2alpha1::api::ListServers as AlphaServers,
        ipam::v1::api::{IP, ListIPs, ListIPsResponse},
        vpc::v2::api::{
            GetPrivateNetwork, ListPrivateNetworks, ListPrivateNetworksResponse, PrivateNetwork,
        },
    },
    endpoint::Destination,
    identity::{AccountScope, Locality, ProjectId, Region, ResourceId, Zone},
};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockError, MockExchange, MockTransport, ResponseFixture,
};
use core::{
    error::Error,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};
use serde_json::{Value, json};

type Recipe<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy)]
struct Selection<'a> {
    project: ProjectId<'a>,
    vpc: ResourceId<'a>,
    zone: Zone,
}

impl Selection<'_> {
    // Validate *both* clients before the first read, even when the origins coincide.
    fn check<O: Operation>(self, actual: Destination<'_>, locality: Locality) -> Recipe {
        let expected =
            Destination::control(O::route(locality)?, AccountScope::Project(self.project))?;
        if actual != expected {
            return Err(ContractError::Scope.into());
        }
        Ok(())
    }
}

// These deliberately small reports only accept a complete first page.
fn complete(page: Option<Page>) -> Result<usize, ContractError> {
    let page = page.ok_or(ContractError::Missing)?;
    let total = page.total().ok_or(ContractError::Missing)?;
    if usize::try_from(total) != Ok(page.count()) {
        return Err(ContractError::Limit);
    }
    Ok(page.count())
}

fn network_id<'a>(
    networks: &'a ControlResponse<ListPrivateNetworks>,
    name: &str,
) -> Result<Observed<'a>, ContractError> {
    complete(networks.page())?;
    let rows = networks
        .data()?
        .get(ListPrivateNetworksResponse::PRIVATE_NETWORKS)?
        .required()?;
    // The provider's name filter is a substring search, not a unique key.
    let mut matched = None;
    for row in rows.iter() {
        let network = row?;
        let label = network.get(PrivateNetwork::NAME)?.required()?;
        if label.inspect(|s| s == name)? {
            if matched.is_some() {
                return Err(ContractError::Duplicate);
            }
            matched = Some(network.get(PrivateNetwork::ID)?.required()?);
        }
    }
    matched.ok_or(ContractError::Missing)
}

#[derive(Debug, PartialEq, Eq)]
struct Fleet {
    servers: usize,
    running: usize,
}

fn summarize(
    reply: &ControlResponse<ListServers>,
    network: ResourceId<'_>,
) -> Result<Fleet, ContractError> {
    let servers = complete(reply.page())?;
    let rows = reply
        .data()?
        .get(ListServersResponse::SERVERS)?
        .required()?;
    let mut running = 0_usize;
    for row in rows.iter() {
        let server = row?;
        // A server can be multi-homed. Verify membership and count it only once.
        let mut attached = false;
        for nic in server.get(Server::PRIVATE_NICS)?.required()?.iter() {
            let id = nic?.get(PrivateNIC::PRIVATE_NETWORK_ID)?.required()?;
            attached |= id.inspect(|s| s == network.as_str())?;
        }
        if !attached {
            return Err(ContractError::Scope);
        }
        let state = server.get(Server::STATE)?.required()?;
        if state.inspect(|s| s == "running")? {
            running = running.checked_add(1).ok_or(ContractError::Limit)?;
        }
    }
    Ok(Fleet { servers, running })
}

/// Count Instances in one zone by discovering their Private Network in its parent region.
fn fleet<T>(
    selection: Selection<'_>,
    name: &str,
    vpc: &ControlClient<'_, T>,
    instances: &ControlClient<'_, T>,
    now: WallClockTimestamp,
) -> Recipe<Fleet>
where
    T: BoundTransport + BlockingAuthenticatedTransport,
    T::Error: DeliveryClassified + Send + Sync + 'static,
{
    let region = Locality::Regional(selection.zone.region());
    selection.check::<ListPrivateNetworks>(vpc.destination(), region)?;
    selection.check::<ListServers>(instances.destination(), Locality::Zonal(selection.zone))?;
    let project = selection.project.as_str();
    let request = ListPrivateNetworks::request()?
        .with(ListPrivateNetworks::PROJECT_ID, project)?
        .with(ListPrivateNetworks::VPC_ID, selection.vpc.as_str())?
        .with(ListPrivateNetworks::NAME, name)?
        .with(ListPrivateNetworks::PAGE, 1)?
        .with(ListPrivateNetworks::PAGE_SIZE, 20)?;
    let intent = Intent::default().sensitive();
    // Instance rows may include many attached resources. Reuse a bounded heap buffer.
    let (mut body, mut headers) = (vec![0; 256 * 1024], [0; 1024]);
    let networks = vpc.read_blocking(&request, intent, now, &mut body, &mut headers)?;
    network_id(&networks, name)?.inspect(|id| -> Recipe<Fleet> {
        let network = ResourceId::new(id)?;
        let request = ListServers::request()?
            .with(ListServers::PROJECT, project)?
            .with(ListServers::PRIVATE_NETWORK, network.as_str())?
            .with(ListServers::PAGE, 1)?
            .with(ListServers::PER_PAGE, 20)?;
        let reply = instances.read_blocking(&request, intent, now, &mut body, &mut headers)?;
        Ok(summarize(&reply, network)?)
    })?
}

#[derive(Debug, PartialEq, Eq)]
struct Unattached {
    ipv4: usize,
    ipv6: usize,
}

/// Count existing unattached allocations for the entire regional network, not free capacity.
async fn unattached<T>(
    selection: Selection<'_>,
    network: ResourceId<'_>,
    vpc: &ControlClient<'_, T>,
    ipam: &ControlClient<'_, T>,
    now: WallClockTimestamp,
) -> Recipe<Unattached>
where
    T: BoundTransport + AsyncAuthenticatedTransport + Sync,
    T::Error: DeliveryClassified + Send + Sync + 'static,
{
    let region = Locality::Regional(selection.zone.region());
    selection.check::<GetPrivateNetwork>(vpc.destination(), region)?;
    selection.check::<ListIPs>(ipam.destination(), region)?;
    let (mut body, mut headers) = ([0; 16_384], [0; 1024]);
    let intent = Intent::default().sensitive();
    let request = GetPrivateNetwork::request(network.as_str())?;
    let reply = vpc
        .read_async(&request, intent, now, &mut body, &mut headers)
        .await?;
    // The path binds the network ID, but not the independently selected VPC.
    let parent = reply.data()?.get(PrivateNetwork::VPC_ID)?.required()?;
    if !parent.inspect(|id| id == selection.vpc.as_str())? {
        return Err(ContractError::Scope.into());
    }

    let request = ListIPs::request()?
        .with(ListIPs::PROJECT_ID, selection.project.as_str())?
        .with(ListIPs::PRIVATE_NETWORK_ID, network.as_str())?
        .with(ListIPs::ATTACHED, false)?
        .with(ListIPs::PAGE, 1)?
        .with(ListIPs::PAGE_SIZE, 20)?;
    let reply = ipam
        .read_async(&request, intent, now, &mut body, &mut headers)
        .await?;
    complete(reply.page())?;
    let mut counts = Unattached { ipv4: 0, ipv6: 0 };
    for allocation in reply.data()?.get(ListIPsResponse::IPS)?.required()?.iter() {
        let count = if allocation?.get(IP::IS_IPV6)?.required()? {
            &mut counts.ipv6
        } else {
            &mut counts.ipv4
        };
        *count = count.checked_add(1).ok_or(ContractError::Limit)?;
    }
    Ok(counts)
}

// Fixtures are deliberately separate from the report code. No headers, paths
// or JSON need to be assembled by the consumer running either report.
const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const VPC: &str = "22222222-2222-4222-8222-222222222222";
const NETWORK: &str = "33333333-3333-4333-8333-333333333333";
const OTHER: &str = "44444444-4444-4444-8444-444444444444";
const SERVER: &str = "55555555-5555-4555-8555-555555555555";
const NIC: &str = "66666666-6666-4666-8666-666666666666";
const SECOND: &str = "77777777-7777-4777-8777-777777777777";
const SECOND_NIC: &str = "88888888-8888-4888-8888-888888888888";
const OTHER_NIC: &str = "99999999-9999-4999-8999-999999999999";
const NOW: WallClockTimestamp = WallClockTimestamp::new(1_750_000_000);
const ACCEPT: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];
const REGIONAL: Locality = Locality::Regional(Region::FrPar);
const ZONAL: Locality = Locality::Zonal(Zone::FrPar1);
const NAME: &str = "blue & green";

fn selection() -> Recipe<Selection<'static>> {
    Ok(Selection {
        project: ProjectId::new(PROJECT)?,
        vpc: ResourceId::new(VPC)?,
        zone: Zone::FrPar1,
    })
}

fn client<'a, O: Operation>(
    project: ProjectId<'a>,
    locality: Locality,
    exchanges: &'a [MockExchange<'a>],
) -> Recipe<ControlClient<'a, MockTransport<'a>>> {
    let route = O::route(locality)?;
    let account = AccountScope::Project(project);
    let origin = Destination::control(route, account)?;
    assert_eq!(origin.identity().host(), "api.scaleway.com");
    let mock = MockTransport::new(exchanges).with_endpoint(origin.identity());
    Ok(ControlClient::with_trusted_transport(route, account, mock)?)
}

fn get<'a>(target: &'a str, reply: ResponseFixture<'a>) -> Recipe<MockExchange<'a>> {
    let expected = ExpectedRequest::new(Method::Get, RequestTarget::new(target)?)
        .with_headers(RequestHeaders::new(ACCEPT)?);
    Ok(MockExchange::new(expected, reply))
}

fn success(data: &[u8]) -> Recipe<ResponseFixture<'_>> {
    Ok(ResponseFixture::success(FixtureBody::new(data)?).with_content_type("application/json"))
}

fn changed(original: &Value, pointer: &str, replacement: &str) -> Recipe<Value> {
    let mut copy = original.clone();
    let field = copy.pointer_mut(pointer).ok_or("missing fixture field")?;
    assert!(field.as_str().is_some_and(|s| s != replacement));
    *field = replacement.into();
    Ok(copy)
}

fn network(id: &str, name: &str) -> Value {
    json!({"id": id, "project_id": PROJECT, "vpc_id": VPC, "region": "fr-par", "name": name})
}

fn networks(rows: &[Value], total: usize) -> Value {
    json!({"private_networks": rows, "total_count": total})
}

fn instance(server: &str, state: &str, nics: &[Value]) -> Value {
    json!({"id": server, "project": PROJECT, "zone": "fr-par-1", "state": state, "private_nics": nics})
}

fn nic(id: &str, server: &str, network: &str) -> Value {
    json!({"id": id, "server_id": server, "private_network_id": network, "zone": "fr-par-1"})
}

fn fleet_case(rows: &Value, id: &str, servers: &Value, total: &[u8]) -> Recipe<Fleet> {
    let s = selection()?;
    let path = format!(
        "/vpc/v2/regions/fr-par/private-networks?page=1&page_size=20&name=blue%20%26%20green&project_id={PROJECT}&vpc_id={VPC}"
    );
    let rows = serde_json::to_vec(rows)?;
    let vpc = [get(&path, success(&rows)?)?];
    let path = format!(
        "/instance/v1/zones/fr-par-1/servers?per_page=20&page=1&project={PROJECT}&private_network={id}"
    );
    let mut storage = [0; 128];
    let mut headers = ResponseHeaders::new(&mut storage);
    headers.try_push("X-Total-Count", total, HeaderSensitivity::Sensitive)?;
    let servers = serde_json::to_vec(servers)?;
    let instances = [get(&path, success(&servers)?.with_headers(headers))?];
    fleet(
        s,
        NAME,
        &client::<ListPrivateNetworks>(s.project, REGIONAL, &vpc)?,
        &client::<ListServers>(s.project, ZONAL, &instances)?,
        NOW,
    )
}

fn rejected<T>(result: Recipe<T>, reason: ContractError) -> Recipe {
    let error = result.err().ok_or("unexpected report")?;
    assert_eq!(error.downcast_ref::<ContractError>(), Some(&reason));
    Ok(())
}

fn foreign_reply<T>(result: Recipe<T>) -> Recipe {
    let error = result.err().ok_or("accepted a foreign resource")?;
    assert!(matches!(
        error.downcast_ref::<CallError<MockError>>(),
        Some(CallError::Decode(ContractError::Scope))
    ));
    Ok(())
}

#[test]
fn discover_by_name_then_count_only_verified_zonal_members() -> Recipe {
    for (chosen, decoy) in [(NETWORK, OTHER), (OTHER, NETWORK)] {
        let rows = networks(
            &[network(decoy, "blue & green-old"), network(chosen, NAME)],
            2,
        );
        let nics = [nic(OTHER_NIC, SERVER, decoy), nic(NIC, SERVER, chosen)];
        let first = instance(SERVER, "running", &nics);
        let second = instance(SECOND, "future_state", &[nic(SECOND_NIC, SECOND, chosen)]);
        let servers = json!({"servers": [first, second]});
        let report = fleet_case(&rows, chosen, &servers, b"2")?;
        assert_eq!((report.servers, report.running), (2, 1));
    }
    Ok(())
}

#[test]
fn never_silently_pick_a_substring_duplicate_or_partial_page() -> Recipe {
    let empty = json!({"servers": []});
    let report = |rows: &Value, total: &[u8]| fleet_case(rows, NETWORK, &empty, total);
    let similar = networks(&[network(OTHER, "blue & green-old")], 1);
    let duplicate = networks(&[network(NETWORK, NAME), network(OTHER, NAME)], 2);
    let partial = networks(&[network(NETWORK, NAME)], 2);
    rejected(report(&similar, b"0"), ContractError::Missing)?;
    rejected(report(&duplicate, b"0"), ContractError::Duplicate)?;
    rejected(report(&partial, b"0"), ContractError::Limit)?;
    let rows = networks(&[network(NETWORK, NAME)], 1);
    rejected(report(&rows, b"1"), ContractError::Limit)?;
    let no_matches = report(&rows, b"0")?;
    assert_eq!((no_matches.servers, no_matches.running), (0, 0));
    Ok(())
}

#[test]
fn reject_cross_project_wrong_parent_and_unrelated_nics() -> Recipe {
    let rows = networks(&[network(NETWORK, NAME)], 1);
    let item = instance(SERVER, "running", &[nic(NIC, SERVER, NETWORK)]);
    let servers = json!({"servers": [item]});
    let report = |nets: &Value, items: &Value| fleet_case(nets, NETWORK, items, b"1");
    for path in [
        "/private_networks/0/vpc_id",
        "/private_networks/0/project_id",
    ] {
        foreign_reply(report(&changed(&rows, path, OTHER)?, &servers))?;
    }
    for (path, replacement) in [
        ("/servers/0/project", OTHER),
        ("/servers/0/zone", "fr-par-2"),
        ("/servers/0/private_nics/0/zone", "fr-par-2"),
        ("/servers/0/private_nics/0/server_id", SECOND),
    ] {
        foreign_reply(report(&rows, &changed(&servers, path, replacement)?))?;
    }
    let field = "/servers/0/private_nics/0/private_network_id";
    let unrelated = changed(&servers, field, OTHER)?;
    let mut incomplete = servers;
    incomplete
        .pointer_mut("/servers/0/private_nics/0")
        .and_then(Value::as_object_mut)
        .and_then(|nic| nic.remove("private_network_id"))
        .ok_or("missing fixture network ID")?;
    rejected(report(&rows, &unrelated), ContractError::Scope)?;
    rejected(report(&rows, &incomplete), ContractError::Missing)?;
    Ok(())
}

#[test]
fn reject_mixed_clients_before_dispatch() -> Recipe {
    let s = selection()?;
    let vpc = client::<ListPrivateNetworks>(s.project, REGIONAL, &[])?;
    for wrong in [
        client::<ListServers>(ProjectId::new(OTHER)?, ZONAL, &[])?,
        client::<ListServers>(s.project, Locality::Zonal(Zone::FrPar2), &[])?,
        client::<AlphaServers>(s.project, ZONAL, &[])?,
        client::<ListIPs>(s.project, REGIONAL, &[])?,
    ] {
        rejected(fleet(s, NAME, &vpc, &wrong, NOW), ContractError::Scope)?;
    }
    Ok(())
}

// Only the deterministic testkit transport completes on its first poll.
fn immediate<T>(f: impl Future<Output = Recipe<T>> + Send) -> Recipe<T> {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => result,
        Poll::Pending => Err("offline exchange stalled".into()),
    }
}

fn ipam_case(network: &Value, ips: &Value) -> Recipe<Unattached> {
    let s = selection()?;
    let path = format!("/vpc/v2/regions/fr-par/private-networks/{NETWORK}");
    let network = serde_json::to_vec(network)?;
    let vpc = [get(&path, success(&network)?)?];
    let path = format!(
        "/ipam/v1/regions/fr-par/ips?page=1&page_size=20&project_id={PROJECT}&attached=false&private_network_id={NETWORK}"
    );
    let ips = serde_json::to_vec(ips)?;
    let ipam = [get(&path, success(&ips)?)?];
    immediate(unattached(
        s,
        ResourceId::new(NETWORK)?,
        &client::<GetPrivateNetwork>(s.project, REGIONAL, &vpc)?,
        &client::<ListIPs>(s.project, REGIONAL, &ipam)?,
        NOW,
    ))
}

#[test]
fn async_report_preserves_the_regional_pool_and_both_address_families() -> Recipe {
    let selected = network(NETWORK, NAME);
    let allocation = |id: &str, address: &str, ipv6: bool| {
        json!({
            "id": id, "project_id": PROJECT, "region": "fr-par",
            "source": {"private_network_id": NETWORK}, "address": address, "is_ipv6": ipv6,
        })
    };
    let ips = json!({"ips": [
        allocation("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "10.12.0.4/24", false),
        allocation("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "10.12.0.5/24", false),
        allocation("cccccccc-cccc-4ccc-8ccc-cccccccccccc", "fd12::2/64", true)
    ], "total_count": 3});
    assert_eq!(ipam_case(&selected, &ips)?, Unattached { ipv4: 2, ipv6: 1 });
    let parent = changed(&selected, "/vpc_id", OTHER)?;
    rejected(ipam_case(&parent, &ips), ContractError::Scope)?;
    foreign_reply(ipam_case(&changed(&selected, "/id", OTHER)?, &ips))?;
    for (path, replacement) in [
        ("/ips/2/source/private_network_id", OTHER),
        ("/ips/2/project_id", OTHER),
        ("/ips/2/region", "nl-ams"),
    ] {
        foreign_reply(ipam_case(&selected, &changed(&ips, path, replacement)?))?;
    }
    let mut attached = ips;
    let resource = json!({"id": NIC, "type": "custom"});
    let last = attached
        .pointer_mut("/ips/2")
        .and_then(Value::as_object_mut)
        .ok_or("missing IP")?;
    assert!(last.insert("resource".into(), resource).is_none());
    foreign_reply(ipam_case(&selected, &attached))?;
    let partial = json!({"ips": [], "total_count": 3});
    rejected(ipam_case(&selected, &partial), ContractError::Limit)?;
    Ok(())
}
