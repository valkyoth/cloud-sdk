use super::bill::*;
use super::ipv6::*;
use super::virtual_server::*;
use super::*;

#[test]
fn invoices_refunds_and_order_eligibility_are_not_orders() -> Result<()> {
    let money = r#"{"currency_code":"EUR","units":"10","nanos":123}"#;
    let item = format!(
        r#"{{"id":"17","status":"paid","total_with_taxes":{money},"total_without_taxes":null}}"#
    );
    let file = r#"{"name":"17.pdf","content_type":"application/pdf","content":"JVBERg=="}"#;
    let _ = read!(
        Billing,
        CanOrder::request(PROJECT)?,
        &format!("/dedibox/v1/can-order?project_id={PROJECT}"),
        r#"{"can_order":false,"quota_ok":false}"#,
    );
    let _ = read!(
        Billing,
        ListInvoices::request()?.with(ListInvoices::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/invoices?project_id={PROJECT}"),
        &list("invoices", &item),
    );
    let _ = read!(
        Billing,
        GetInvoice::request(17)?,
        "/dedibox/v1/invoices/17",
        &item
    );
    let _ = read!(
        Billing,
        DownloadInvoice::request(17)?,
        "/dedibox/v1/invoices/17/download",
        file
    );
    let _ = read!(
        Billing,
        ListRefunds::request()?.with(ListRefunds::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/refunds?project_id={PROJECT}"),
        &list("refunds", &item),
    );
    let _ = read!(
        Billing,
        GetRefund::request(17)?,
        "/dedibox/v1/refunds/17",
        &item
    );
    let _ = read!(
        Billing,
        DownloadRefund::request(17)?,
        "/dedibox/v1/refunds/17/download",
        file
    );
    Ok(())
}

#[test]
fn first_ipv6_block_has_no_path_id_and_subnets_are_unpaged() -> Result<()> {
    let _ = read!(
        Ipv6,
        GetIPv6Block::request()?.with(GetIPv6Block::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/ipv6-block?project_id={PROJECT}"),
        BLOCK,
    );
    let _ = read!(
        Ipv6,
        GetIPv6BlockQuotas::request()?.with(GetIPv6BlockQuotas::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/ipv6-block-quotas?project_id={PROJECT}"),
        &list("quotas", r#"{"quota":"4294967296","cidr":64}"#),
    );
    let all = read!(
        Ipv6,
        ListIPv6Blocks::request()?.with(ListIPv6Blocks::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/ipv6-blocks?project_id={PROJECT}"),
        &list("ipv6_blocks", BLOCK),
    );
    assert!(all.page().is_none());
    let _ = read!(
        Ipv6,
        ListIPv6BlockSubnetsAvailable::request(12)?,
        "/dedibox/v1/ipv6-blocks/12/subnets",
        &list(
            "subnet_availables",
            r#"{"address":"2001:db8:0:2::","cidr":64}"#
        ),
    );
    Ok(())
}

#[test]
fn vps_uses_opaque_ids_global_routes_and_exclusive_scopes() -> Result<()> {
    let offer = r#"{"id":"basic","name":"Small","hardware_specs":{"core_count":1,"storage_bytes":"4096","ram_bytes":"1024"}}"#;
    let _ = read!(
        Vps,
        GetServer::request("vps-42")?,
        "/vps/v1/servers/vps-42",
        &virtual_item()
    );
    let result = read!(
        Vps,
        ListServers::request()?.with(ListServers::PROJECT_ID, PROJECT)?,
        &format!("/vps/v1/servers?project_id={PROJECT}"),
        &list("servers", &virtual_item()),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let expected = ListServers::request()?.with(ListServers::ORGANIZATION_ID, ORG)?;
    let checked = DedicatedReview::for_request(Access::Vps, org(), Locality::Global, &expected);
    let _ = Case {
        account: org(),
        ..case(Access::Vps, &checked)
    }
    .exchange(
        ListServers::request()?.with(ListServers::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("/vps/v1/servers?organization_id={ORG}"),
        None,
        &list("servers", &virtual_item()),
    );
    let _ = read!(
        Vps,
        GetOffer::request("basic")?,
        "/vps/v1/offers/basic",
        offer
    );
    let _ = read!(
        Vps,
        ListOffers::request()?,
        "/vps/v1/offers",
        &list("offers", offer)
    );
    let _ = read!(
        Vps,
        ListOS::request()?,
        "/vps/v1/os",
        &list("os", r#"{"id":"42","name":"Example"}"#)
    );
    let _ = read!(
        Vps,
        ListLocations::request()?.with(ListLocations::PAGE_SIZE, 5)?,
        "/vps/v1/locations?page_size=5",
        r#"{"total_count":"4294967296","locations":[{"id":"par","available_offer_ids":["basic"]}]}"#,
    );
    Ok(())
}
