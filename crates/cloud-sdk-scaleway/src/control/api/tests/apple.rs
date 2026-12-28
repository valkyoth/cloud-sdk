use super::super::apple_silicon::v1alpha1::{api::*, private_network::*};
use super::*;
use crate::identity::Zone;
use crate::wire::scalar::{Duration, Timestamp};
use AppleEffect::*;
use alloc::{format, string::String};

mod guards;
mod invalid;
mod network;
mod orders;
mod runners;

const BASE: &str = "/apple-silicon/v1alpha1/zones/fr-par-3";
const ID: &str = "33333333-3333-4333-8333-333333333333";
const OS_ID: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";
const RUNNER: &str = "66666666-6666-4666-8666-666666666666";
const IP: &str = "77777777-7777-4777-8777-777777777777";
const NETWORK: &str = "88888888-8888-4888-8888-888888888888";
const BPS: u64 = 1_000_000_000;
const NOW: &str = "2026-03-01T04:05:06.1Z";
const END: &str = "2026-03-02T03:04:05.01Z";

fn case() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar3),
        intent: Intent::default().sensitive(),
    }
}

fn review<O: Operation>(path: &'static [&'static str]) -> AppleReview<'static> {
    AppleReview::for_operation::<O>(project(), Zone::FrPar3, path)
}

fn approved<'a>(evidence: &'a AppleReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().apple(evidence),
        ..case()
    }
}

fn os() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","name":"Sonoma 14.3","is_beta":false,"zone":"fr-par-3","#,
            r#""supported_server_types":[{{"server_type":"M2-M","fast_delivery_available":true}}]}}"#
        ),
        OS_ID
    )
}

fn offer_json() -> String {
    format!(
        concat!(
            r#"{{"name":"M2-M","zone":"fr-par-3","stock":"low_stock","minimum_lease_duration":"86400s","#,
            r#""cpu":{{"core_count":8}},"memory":{{"capacity":16000000000}},"disk":{{"capacity":256000000000}},"#,
            r#""network":{{"default_public_bandwidth":1000000000,"supported_bandwidth":[1000000000,2000000000]}},"#,
            r#""default_os":{}}}"#
        ),
        os()
    )
}

fn offer() -> Result<ControlResponse<GetServerType>> {
    Ok(case().exchange(
        GetServerType::request("M2-M")?,
        Method::Get,
        &format!("{BASE}/server-type/M2-M"),
        None,
        &offer_json(),
    ))
}

fn price(hardware: u128, network: u128) -> ApplePrice {
    ApplePrice::new(ok(CurrencyCode::new("EUR")), 2, hardware, network, 120)
}

fn lease(typ: &ControlResponse<GetServerType>) -> Result<AppleLease<'_>> {
    AppleLease::new(
        typ,
        AppleCommitment::Day,
        Duration::new(86400, 0)?,
        BPS,
        1,
        price(100, 0),
    )
}

fn server() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","project_id":"{}","organization_id":"{}","zone":"fr-par-3","type":"M2-M","#,
            r#""name":"studio","created_at":"2026-03-01T03:04:05.01Z","updated_at":"2026-03-01T03:05:10Z","#,
            r#""deletable_at":"{}","deletion_scheduled":false,"delivered":true,"status":"ready","#,
            r#""ip":"192.0.2.1","vnc_port":5900,"vnc_url":"vnc://demo:example@192.0.2.1:5900","#,
            r#""ssh_username":"demo","sudo_password":"example","vpc_status":"vpc_disabled","#,
            r#""commitment":{{"type":"duration_24h","cancelled":false}},"public_bandwidth_bps":1000000000,"#,
            r#""os":{},"kext_enabled":false}}"#
        ),
        ID,
        PROJECT,
        ORG,
        END,
        os()
    )
}

fn read_server(body: &str) -> Result<ControlResponse<GetServer>> {
    Ok(case().exchange(
        GetServer::request(ID)?,
        Method::Get,
        &format!("{BASE}/servers/{ID}"),
        None,
        body,
    ))
}

#[test]
fn offer_image_and_page_observations_are_zone_bound() -> Result<()> {
    let cx = Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..case()
    };
    let _ = cx.exchange(
        ListServerTypes::request()?,
        Method::Get,
        &format!("{BASE}/server-types"),
        None,
        &format!(r#"{{"server_types":[{}]}}"#, offer_json()),
    );
    let response = offer()?;
    assert!(
        response
            .data()?
            .get(ServerType::MINIMUM_LEASE_DURATION)?
            .required()?
            .inspect(|s| s == "86400s")?
    );
    let list = ListOS::request()?
        .with(ListOS::SERVER_TYPE, "M2-M")?
        .with(ListOS::PAGE, 1)?
        .with(ListOS::PAGE_SIZE, 10)?
        .with(ListOS::NAME, "Sonoma 14")?;
    let result = cx.exchange(
        list,
        Method::Get,
        &format!("{BASE}/os?page=1&page_size=10&server_type=M2-M&name=Sonoma%2014"),
        None,
        &format!(r#"{{"os":[{}],"total_count":1}}"#, os()),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let image = cx.exchange(
        GetOS::request(OS_ID)?,
        Method::Get,
        &format!("{BASE}/os/{OS_ID}"),
        None,
        &os(),
    );
    assert!(
        image
            .data()?
            .get(OS::ID)?
            .required()?
            .inspect(|v| v == OS_ID)?
    );
    Ok(())
}

#[test]
fn project_inventory_and_scoped_credentials_do_not_publish_addresses() -> Result<()> {
    let server = server();
    let bare = Case {
        intent: Intent::default(),
        ..case()
    };
    bare.rejects(&GetServer::request(ID)?, ContractError::Intent);
    let item = read_server(&server)?;
    let access = item.data()?.get(Server::VNC_URL)?.required()?;
    assert_eq!(format!("{access:?}"), "Observed([redacted])");
    assert!(access.inspect(|s| s.starts_with("vnc://"))?);
    let list = ListServers::request()?
        .with(ListServers::ORDER_BY, "created_at_desc")?
        .with(ListServers::PROJECT_ID, PROJECT)?
        .with(ListServers::PAGE, 2)?
        .with(ListServers::PAGE_SIZE, 10)?;
    bare.rejects(&list, ContractError::Intent);
    let response = case().exchange(
        list,
        Method::Get,
        &format!(
            "{BASE}/servers?order_by=created_at_desc&project_id={PROJECT}&page=2&page_size=10"
        ),
        None,
        &format!(r#"{{"servers":[{server}],"total_count":11}}"#),
    );
    assert_eq!(response.page().and_then(Page::total), Some(11));
    let _ = Case {
        account: org(),
        ..case()
    }
    .exchange(
        ListServers::request()?.with(ListServers::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{BASE}/servers?organization_id={ORG}"),
        None,
        r#"{"servers":[],"total_count":0}"#,
    );
    Ok(())
}
