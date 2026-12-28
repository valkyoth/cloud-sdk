use super::*;
use link::*;

pub(super) fn hosted() -> String {
    format!(
        r#"{{{},"status":"requested","pop_id":"{POP}","bandwidth_mbps":"1000","enable_route_propagation":false,"partner":{{"partner_id":"{PARTNER}","pairing_key":"fixture-only","l3_connectivity":true}}}}"#,
        identity(LINK)
    )
}

fn dedicated() -> String {
    format!(
        r#"{{{},"status":"active","pop_id":"{POP}","bandwidth_mbps":1000,"enable_route_propagation":false,"self":{{"connection_id":"{LINE}"}},"vlan":200,"peer_bgp_config":{{"asn":64512,"ipv4":"192.0.2.1/30"}}}}"#,
        identity(LINK)
    )
}

#[test]
fn catalog_and_dedicated_capacity() -> Result<()> {
    let pop = format!(
        r#"{{"id":"{POP}","name":"par01","region":"fr-par","available_link_bandwidths_mbps":[1000,2000]}}"#
    );
    let partner = format!(
        r#"{{"id":"{PARTNER}","name":"operator","region":"fr-par","l3_connectivity":true}}"#
    );
    let line = format!(
        r#"{{{},"pop_id":"{POP}","status":"active","bandwidth_mbps":"10000","available_link_bandwidths":["1000","2000"],"vlan_range":{{"start":100,"end":300}}}}"#,
        identity(LINE)
    );
    let _ = cx().exchange(
        ListPops::request()?
            .with(ListPops::LINK_BANDWIDTH_MBPS, 1000)?
            .with(ListPops::DEDICATED_AVAILABLE, true)?,
        Method::Get,
        &format!("{INTERLINK}/pops?link_bandwidth_mbps=1000&dedicated_available=true"),
        None,
        &page("pops", &pop),
    );
    let _ = cx().exchange(
        GetPop::request(POP)?,
        Method::Get,
        &format!("{INTERLINK}/pops/{POP}"),
        None,
        &pop,
    );
    let _ = cx().exchange(
        ListPartners::request()?
            .with(ListPartners::POP_IDS, &[POP])?
            .with(ListPartners::L3_CONNECTIVITY, true)?,
        Method::Get,
        &format!("{INTERLINK}/partners?pop_ids={POP}&l3_connectivity=true"),
        None,
        &page("partners", &partner),
    );
    let _ = cx().exchange(
        GetPartner::request(PARTNER)?,
        Method::Get,
        &format!("{INTERLINK}/partners/{PARTNER}"),
        None,
        &partner,
    );
    let base = format!("{INTERLINK}/dedicated-connections");
    let list = cx().exchange(
        ListDedicatedConnections::request()?
            .with(ListDedicatedConnections::PAGE_SIZE, 1)?
            .with(ListDedicatedConnections::PROJECT_ID, PROJECT)?
            .with(ListDedicatedConnections::POP_ID, POP)?,
        Method::Get,
        &format!("{base}?page_size=1&project_id={PROJECT}&pop_id={POP}"),
        None,
        &page("connections", &line),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = cx().exchange(
        GetDedicatedConnection::request(LINE)?,
        Method::Get,
        &format!("{base}/{LINE}"),
        None,
        &line,
    );
    Ok(())
}

#[test]
fn hosted_and_dedicated_links_preserve_provisioning_failures() -> Result<()> {
    let base = format!("{INTERLINK}/links");
    let item = hosted();
    let _=approved(&review::<CreateLink>(None).hosted(id(POP),id(PARTNER),1000)).exchange(
        CreateLink::request(PROJECT,"edge",POP,1000)?.with(CreateLink::PARTNER_ID,PARTNER)?,
        Method::Post,&base,Some(&format!(r#"{{"project_id":"{PROJECT}","name":"edge","pop_id":"{POP}","bandwidth_mbps":1000,"partner_id":"{PARTNER}"}}"#)),&item);
    let _=approved(&review::<CreateLink>(None).dedicated(id(POP),id(LINE),1000).peering(Some(200),Some(64512))).exchange(
        CreateLink::request(PROJECT,"edge",POP,1000)?.with(CreateLink::CONNECTION_ID,LINE)?.with(CreateLink::PEER_ASN,64512)?.with(CreateLink::VLAN,200)?,
        Method::Post,&base,Some(&format!(r#"{{"project_id":"{PROJECT}","name":"edge","pop_id":"{POP}","bandwidth_mbps":1000,"connection_id":"{LINE}","peer_asn":64512,"vlan":200}}"#)),&dedicated());
    let _ = cx().exchange(
        ListLinks::request()?
            .with(ListLinks::PROJECT_ID, PROJECT)?
            .with(ListLinks::PARTNER_ID, PARTNER)?
            .with(ListLinks::KIND, "l3_hosted")?,
        Method::Get,
        &format!("{base}?project_id={PROJECT}&partner_id={PARTNER}&kind=l3_hosted"),
        None,
        &page("links", &item),
    );
    let base = format!("{base}/{LINK}");
    for status in ["limited_connectivity", "all_down", "failed", "provisioning"] {
        let reply = cx().exchange(
            GetLink::request(LINK)?,
            Method::Get,
            &base,
            None,
            &item.replace("requested", status),
        );
        assert!(
            reply
                .data()?
                .get(Link::STATUS)?
                .required()?
                .inspect(|v| v == status)?
        );
    }
    let _ = approved(&review::<UpdateLink>(Some(LINK))).exchange(
        UpdateLink::request(LINK)?.with(UpdateLink::TAGS, &["primary", "west"])?,
        Method::Patch,
        &base,
        Some(r#"{"tags":["primary","west"]}"#),
        &item.replace("\"name\"", r#""tags":["primary","west"],"name""#),
    );
    let _ = approved(&review::<DeleteLink>(Some(LINK)).continuity()).exchange(
        DeleteLink::request(LINK)?,
        Method::Delete,
        &base,
        None,
        &item.replace("requested", "deprovisioning"),
    );
    Ok(())
}

#[test]
fn link_attachment_and_routing() -> Result<()> {
    let path = format!("{INTERLINK}/links/{LINK}");
    let item = dedicated();
    let attached = item.replace("\"vlan\"", &format!(r#""vpc_id":"{NETWORK}","vlan""#));
    let routed = attached.replace(
        "\"vlan\"",
        &format!(r#""routing_policy_v4_id":"{POLICY}","vlan""#),
    );
    let _ = approved(&review::<AttachVpc>(Some(LINK)).peer(id(NETWORK))).exchange(
        AttachVpc::request(LINK, NETWORK)?,
        Method::Post,
        &format!("{path}/attach-vpc"),
        Some(&format!(r#"{{"vpc_id":"{NETWORK}"}}"#)),
        &attached,
    );
    let policy = format!(r#"{{"routing_policy_id":"{POLICY}"}}"#);
    let _ = approved(&review::<AttachRoutingPolicy>(Some(LINK)).peer(id(POLICY))).exchange(
        AttachRoutingPolicy::request(LINK, POLICY)?,
        Method::Post,
        &format!("{path}/attach-routing-policy"),
        Some(&policy),
        &routed,
    );
    let _ = approved(
        &review::<SetRoutingPolicy>(Some(LINK))
            .peer(id(POLICY))
            .continuity(),
    )
    .exchange(
        SetRoutingPolicy::request(LINK, POLICY)?,
        Method::Post,
        &format!("{path}/set-routing-policy"),
        Some(&policy),
        &routed,
    );
    let _ = approved(&review::<EnableRoutePropagation>(Some(LINK)).propagate()).exchange(
        EnableRoutePropagation::request(LINK)?,
        Method::Post,
        &format!("{path}/enable-route-propagation"),
        Some("{}"),
        &routed.replace("false", "true"),
    );
    let _ = approved(&review::<DisableRoutePropagation>(Some(LINK)).continuity()).exchange(
        DisableRoutePropagation::request(LINK)?,
        Method::Post,
        &format!("{path}/disable-route-propagation"),
        Some("{}"),
        &routed,
    );
    let _ = approved(
        &review::<DetachRoutingPolicy>(Some(LINK))
            .peer(id(POLICY))
            .continuity(),
    )
    .exchange(
        DetachRoutingPolicy::request(LINK, POLICY)?,
        Method::Post,
        &format!("{path}/detach-routing-policy"),
        Some(&policy),
        &attached,
    );
    let _ = approved(&review::<DetachVpc>(Some(LINK)).continuity()).exchange(
        DetachVpc::request(LINK)?,
        Method::Post,
        &format!("{path}/detach-vpc"),
        Some("{}"),
        &item,
    );
    Ok(())
}

#[test]
fn amsterdam_is_in_the_operation_region_enum() -> Result<()> {
    let cx = Case {
        locality: Locality::Regional(Region::NlAms),
        ..cx()
    };
    let _ = cx.exchange(
        ListPops::request()?,
        Method::Get,
        "/interlink/v1beta1/regions/nl-ams/pops",
        None,
        r#"{"pops":[],"total_count":0}"#,
    );
    Ok(())
}
