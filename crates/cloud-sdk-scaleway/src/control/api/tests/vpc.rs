use super::super::ipam::v1::api::*;
use super::super::vpc::v2::{api::*, routes_with_nexthop::ListRoutesWithNexthop};
use super::*;
use crate::identity::Region;
use alloc::{format, string::String};

mod faults;
mod rejected;
mod reservations;
mod traffic;
mod updates;

fn approve(change: VpcChange<'_>) -> Case<'_> {
    Case {
        intent: cx().intent.vpc_change(project(), Region::FrPar, change),
        ..cx()
    }
}

fn observed_vpc(data: &str) -> Result<ControlResponse<GetVPC>> {
    Ok(cx().exchange(
        GetVPC::request(VPC_ID)?,
        Method::Get,
        &format!("{V}/vpcs/{VPC_ID}"),
        None,
        data,
    ))
}

fn observed_network(data: &str) -> Result<ControlResponse<GetPrivateNetwork>> {
    Ok(cx().exchange(
        GetPrivateNetwork::request(PN)?,
        Method::Get,
        &format!("{V}/private-networks/{PN}"),
        None,
        data,
    ))
}

fn observed_route(data: &str) -> Result<ControlResponse<GetRoute>> {
    Ok(cx().exchange(
        GetRoute::request(ROUTE)?,
        Method::Get,
        &format!("{V}/routes/{ROUTE}"),
        None,
        data,
    ))
}

fn observed_ip(data: &str) -> Result<ControlResponse<GetIP>> {
    Ok(cx().exchange(
        GetIP::request(IP_ID)?,
        Method::Get,
        &format!("{I}/{IP_ID}"),
        None,
        data,
    ))
}

const VPC_ID: &str = "33333333-3333-4333-8333-333333333333";
const PN: &str = "44444444-4444-4444-8444-444444444444";
const SUBNET: &str = "55555555-5555-4555-8555-555555555555";
const PEER: &str = "66666666-6666-4666-8666-666666666666";
const CONNECTOR: &str = "77777777-7777-4777-8777-777777777777";
const RULE: &str = "88888888-8888-4888-8888-888888888888";
const ROUTE: &str = "99999999-9999-4999-8999-999999999999";
const IP_ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const NIC: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const V: &str = "/vpc/v2/regions/fr-par";
const I: &str = "/ipam/v1/regions/fr-par/ips";
const ACL: &str = r#"{"rules":[{"protocol":"TCP","source":"10.0.0.7/24","src_port_low":0,"src_port_high":65535,"destination":"10.1.0.0/16","dst_port_low":443,"dst_port_high":443,"action":"accept","description":"web"}],"default_policy":"drop"}"#;

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn experimental() -> Case<'static> {
    Case {
        intent: cx().intent.experimental(),
        ..cx()
    }
}

fn owner() -> String {
    format!(r#""project_id":"{PROJECT}","organization_id":"{ORG}","region":"fr-par""#)
}

fn vpc() -> String {
    format!(
        r#"{{"id":"{VPC_ID}",{},"name":"lab","is_default":false,"routing_enabled":true,"tags":["a&b"],"srn":"srn://vpc.scw.eu/regions/fr-par/vpcs/{VPC_ID}"}}"#,
        owner()
    )
}

fn subnet() -> String {
    format!(
        r#"{{"id":"{SUBNET}","region":"fr-par","subnet":"10.0.0.0/24","project_id":"{PROJECT}","vpc_id":"{VPC_ID}","private_network_id":"{PN}"}}"#
    )
}

fn network() -> String {
    format!(
        r#"{{"id":"{PN}",{},"name":"lan","vpc_id":"{VPC_ID}","dhcp_enabled":true,"has_object_storage_private_access":false,"subnets":[{}]}}"#,
        owner(),
        subnet()
    )
}

fn connector() -> String {
    format!(
        r#"{{"id":"{CONNECTOR}",{},"name":"link","vpc_id":"{VPC_ID}","target_vpc_id":"{PEER}","status":"peered","peer_info":{{"project_id":"{PN}","organization_id":"{NIC}"}}}}"#,
        owner()
    )
}

fn ingress() -> String {
    format!(
        r#"{{"id":"{RULE}",{},"vpc_id":"{VPC_ID}","is_ipv6":true,"source":"fd00::/64","nexthop_resource_ip":"fd01::1","nexthop_private_network_id":"{PN}"}}"#,
        owner()
    )
}

fn route() -> String {
    format!(
        r#"{{"id":"{ROUTE}","region":"fr-par","vpc_id":"{VPC_ID}","destination":"10.8.0.0/16","type":"custom","is_read_only":false,"nexthop_resource_id":"{NIC}","nexthop_vpc_connector_id":null}}"#
    )
}

fn allocation() -> String {
    format!(
        r#"{{"id":"{IP_ID}","region":"fr-par","project_id":"{PROJECT}","source":{{"private_network_id":"{PN}"}},"address":"10.0.0.7/24","is_ipv6":false}}"#
    )
}

fn attached() -> String {
    allocation().replace(r#""is_ipv6":false"#, &format!(r#""is_ipv6":false,"resource":{{"id":"{NIC}","type":"custom","name":"vm","mac_address":"02:00:00:00:00:ab"}}"#))
}

fn list<O: Operation>(
    case: Case<'_>,
    request: Record<'_, O>,
    path: &str,
    key: &str,
    item: &str,
) -> ControlResponse<O> {
    let result = case.exchange(
        request,
        Method::Get,
        path,
        None,
        &format!(r#"{{"{key}":[{item}],"total_count":1}}"#),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    assert_eq!(result.page().and_then(Page::total), Some(1));
    result
}

#[test]
fn scoped_inventory_includes_nested_subnets_and_honors_query_order() -> Result<()> {
    let req = ListVPCs::request()?
        .with(ListVPCs::IS_DEFAULT, false)?
        .with(ListVPCs::PROJECT_ID, PROJECT)?
        .with(ListVPCs::TAGS, &["a&b", "x y"])?
        .with(ListVPCs::PAGE_SIZE, 2)?
        .with(ListVPCs::PAGE, 1)?;
    let result = list(
        cx(),
        req,
        &format!(
            "{V}/vpcs?page=1&page_size=2&tags=a%26b&tags=x%20y&project_id={PROJECT}&is_default=false"
        ),
        "vpcs",
        &vpc(),
    );
    let objects = result.data()?.get(ListVPCsResponse::VPCS)?.required()?;
    let item = objects.iter().next().ok_or(ContractError::Missing)??;
    assert!(item.get(VPC::ID)?.required()?.inspect(|id| id == VPC_ID)?);
    let _ = cx().exchange(
        GetVPC::request(VPC_ID)?,
        Method::Get,
        &format!("{V}/vpcs/{VPC_ID}"),
        None,
        &vpc(),
    );
    let _ = list(
        cx(),
        ListPrivateNetworks::request()?
            .with(ListPrivateNetworks::PROJECT_ID, PROJECT)?
            .with(ListPrivateNetworks::VPC_ID, VPC_ID)?
            .with(ListPrivateNetworks::PRIVATE_NETWORK_IDS, &[PN, PEER])?
            .with(ListPrivateNetworks::DHCP_ENABLED, true)?
            .with(
                ListPrivateNetworks::OBJECT_STORAGE_PRIVATE_ACCESS_ENABLED,
                false,
            )?,
        &format!(
            "{V}/private-networks?project_id={PROJECT}&private_network_ids={PN}&private_network_ids={PEER}&vpc_id={VPC_ID}&dhcp_enabled=true&object_storage_private_access_enabled=false"
        ),
        "private_networks",
        &network(),
    );
    let _ = cx().exchange(
        GetPrivateNetwork::request(PN)?,
        Method::Get,
        &format!("{V}/private-networks/{PN}"),
        None,
        &network(),
    );
    let _ = list(
        cx(),
        ListSubnets::request()?
            .with(ListSubnets::SUBNET_IDS, &[SUBNET])?
            .with(ListSubnets::PROJECT_ID, PROJECT)?
            .with(ListSubnets::VPC_ID, VPC_ID)?,
        &format!("{V}/subnets?project_id={PROJECT}&subnet_ids={SUBNET}&vpc_id={VPC_ID}"),
        "subnets",
        &subnet(),
    );
    Ok(())
}

#[test]
fn peer_identity_is_not_the_local_owner_and_overlap_is_real() -> Result<()> {
    let _ = list(
        cx(),
        ListVPCConnectors::request()?
            .with(ListVPCConnectors::PROJECT_ID, PROJECT)?
            .with(ListVPCConnectors::VPC_ID, VPC_ID)?
            .with(ListVPCConnectors::TARGET_VPC_ID, PEER)?
            .with(ListVPCConnectors::STATUS, "peered")?,
        &format!(
            "{V}/vpc-connectors?project_id={PROJECT}&vpc_id={VPC_ID}&target_vpc_id={PEER}&status=peered"
        ),
        "vpc_connectors",
        &connector(),
    );
    let path = format!("{V}/vpc-connectors/{CONNECTOR}");
    let _ = cx().exchange(
        GetVPCConnector::request(CONNECTOR)?,
        Method::Get,
        &path,
        None,
        &connector(),
    );
    let _ = list(
        cx(),
        ListSubnetOverlaps::request(CONNECTOR)?.with(ListSubnetOverlaps::ORDER_BY, "subnet_asc")?,
        &format!("{path}/subnet-overlaps?order_by=subnet_asc"),
        "subnet_overlaps",
        &format!(
            r#"{{"subnet_id":"{SUBNET}","subnet":"10.0.0.0/24","target_subnet_id":"{NIC}","target_subnet":"10.0.0.0/16"}}"#
        ),
    );
    Ok(())
}

#[test]
fn routes_acl_and_ingress_keep_match_scope_and_family() -> Result<()> {
    let _ = cx().exchange(
        GetAcl::request(VPC_ID, false)?,
        Method::Get,
        &format!("{V}/vpcs/{VPC_ID}/acl-rules?is_ipv6=false"),
        None,
        ACL,
    );
    let _ = cx().exchange(
        GetRoute::request(ROUTE)?,
        Method::Get,
        &format!("{V}/routes/{ROUTE}"),
        None,
        &route(),
    );
    let req = ListRoutesWithNexthop::request()?
        .with(ListRoutesWithNexthop::VPC_ID, VPC_ID)?
        .with(ListRoutesWithNexthop::NEXTHOP_RESOURCE_ID, NIC)?
        .with(
            ListRoutesWithNexthop::NEXTHOP_RESOURCE_TYPE,
            "instance_private_nic",
        )?
        .with(ListRoutesWithNexthop::CONTAINS, "10.0.0.7/8")?
        .with(ListRoutesWithNexthop::IS_IPV6, false)?;
    cx().rejects(&req, ContractError::Intent);
    let _ = list(
        experimental(),
        req,
        &format!(
            "{V}/routes-with-nexthop?vpc_id={VPC_ID}&nexthop_resource_id={NIC}&nexthop_resource_type=instance_private_nic&contains=10.0.0.7%2F8&is_ipv6=false"
        ),
        "routes",
        &format!(
            r#"{{"route":{},"nexthop_ip":"10.0.0.3","nexthop_resource_type":"instance_private_nic"}}"#,
            route()
        ),
    );
    let _ = list(
        cx(),
        ListIngressRules::request()?
            .with(ListIngressRules::VPC_ID, VPC_ID)?
            .with(ListIngressRules::NEXTHOP_RESOURCE_IP, "fd01::1")?
            .with(ListIngressRules::IS_IPV6, true)?
            .with(ListIngressRules::PROJECT_ID, PROJECT)?,
        &format!(
            "{V}/ingress-rules?vpc_id={VPC_ID}&nexthop_resource_ip=fd01%3A%3A1&is_ipv6=true&project_id={PROJECT}"
        ),
        "rules",
        &ingress(),
    );
    let _ = cx().exchange(
        GetIngressRule::request(RULE)?,
        Method::Get,
        &format!("{V}/ingress-rules/{RULE}"),
        None,
        &ingress(),
    );
    Ok(())
}

#[test]
fn private_and_public_allocations_preserve_host_bits_and_zone() -> Result<()> {
    let req = ListIPs::request()?
        .with(ListIPs::PROJECT_ID, PROJECT)?
        .with(ListIPs::PRIVATE_NETWORK_ID, PN)?
        .with(ListIPs::ATTACHED, true)?
        .with(ListIPs::RESOURCE_IDS, &[NIC])?
        .with(ListIPs::RESOURCE_TYPES, &["custom"])?
        .with(ListIPs::MAC_ADDRESS, "02:00:00:00:00:AB")?
        .with(ListIPs::IP_IDS, &[IP_ID])?;
    let _ = list(
        cx(),
        req,
        &format!(
            "{I}?project_id={PROJECT}&attached=true&resource_ids={NIC}&resource_types=custom&mac_address=02%3A00%3A00%3A00%3A00%3AAB&ip_ids={IP_ID}&private_network_id={PN}"
        ),
        "ips",
        &attached(),
    );
    let data = format!(
        r#"{{"id":"{IP_ID}","region":"fr-par","zone":"fr-par-2","project_id":"{PROJECT}","srn":"srn://ipam.scw.eu/zones/fr-par-2/ips/{IP_ID}","source":{{"zonal":"fr-par-2"}},"address":"2001:db8::cafe/64","is_ipv6":true,"reverses":[{{"hostname":"host.example.","address":"2001:db8::1"}}]}}"#
    );
    let result = cx().exchange(
        GetIP::request(IP_ID)?,
        Method::Get,
        &format!("{I}/{IP_ID}"),
        None,
        &data,
    );
    assert!(
        result
            .data()?
            .get(IP::ADDRESS)?
            .required()?
            .inspect(|ip| ip == "2001:db8::cafe/64")?
    );
    Ok(())
}
