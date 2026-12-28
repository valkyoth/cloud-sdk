use super::*;
use crate::control::flexible_ip::v1alpha1::api as fip;
use fip::{
    CreateFlexibleIP as Create, DeleteFlexibleIP as Delete, GetFlexibleIP as Get,
    ListFlexibleIPs as List, UpdateFlexibleIP as Edit,
};

mod transfer;

const BASE: &str = "/flexible-ip/v1alpha1/zones/fr-par-1/fips";
const MAC: &str = "02:00:5e:10:00:01";
const FREE: Net<'_> = Net::Allocate {
    available: 1,
    ipv6: false,
    target: None,
    reverse: None,
};
const TARGET: MetalTarget<'_> = MetalTarget {
    server: SERVER,
    used: 63,
};

fn ip(id: &str, state: &str, server: Option<&str>, mac: Option<&str>) -> String {
    let parent = server.map_or_else(|| String::from("null"), |id| format!(r#""{id}""#));
    let extra = mac.map_or_else(String::new,|addr| format!(
        r#","mac_address":{{"id":"{id}","mac_address":"{addr}","mac_type":"kvm","status":"ready","zone":"fr-par-1"}}"#));
    let address = if id == IP {
        "192.0.2.10/32"
    } else {
        "192.0.2.11/32"
    };
    format!(
        r#"{{"id":"{id}","organization_id":"{ORG}","project_id":"{PROJECT}","zone":"fr-par-1","status":"{state}","ip_address":"{address}","server_id":{parent},"tags":["edge"],"description":"edge node","reverse":"{DNS}","srn":"srn://flexible-ip.scw.eu/zones/fr-par-1/flexible-ips/{id}"{extra}}}"#
    )
}

fn get(id: &str, body: &str) -> Result<ControlResponse<Get>> {
    Ok(cx(&review::<Get>(&[id])).exchange(
        Get::request(id)?,
        Method::Get,
        &format!("{BASE}/{id}"),
        None,
        body,
    ))
}

fn lease(
    id: &'static str,
    server: Option<&'static str>,
    mac: Option<&'static str>,
) -> Result<MetalLease<'static>> {
    let state = if server.is_some() {
        "attached"
    } else {
        "ready"
    };
    let result = get(id, &ip(id, state, server, mac))?;
    result
        .data()?
        .metal_lease(project(), Zone::FrPar1, id, server, mac)
}

#[test]
fn scoped_inventory_repeated_filters_and_observation() -> Result<()> {
    let item = ip(IP, "attached", Some(SERVER), Some(MAC));
    let list = List::request()?
        .with(List::ORDER_BY, "created_at_asc")?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 2)?
        .with(List::TAGS, &["edge", "other"])?
        .with(List::STATUS, &["attached", "updating"])?
        .with(List::SERVER_IDS, &[SERVER, OTHER])?
        .with(List::PROJECT_ID, PROJECT)?;
    one(cx(&review::<List>(&[])).exchange(list,Method::Get,&format!(
        "{BASE}?order_by=created_at_asc&page=1&page_size=2&tags=edge&tags=other&status=attached&status=updating&server_ids={SERVER}&server_ids={OTHER}&project_id={PROJECT}"),
        None,&page("flexible_ips",&item)));
    let result = get(IP, &item)?;
    let address = result
        .data()?
        .get(fip::FlexibleIP::IP_ADDRESS)?
        .required()?;
    assert!(address.inspect(|v| v == "192.0.2.10/32")?);
    assert_eq!(format!("{address:?}"), "Observed([redacted])");
    Ok(())
}

#[test]
fn quota_billable_allocation_update_and_release() -> Result<()> {
    let v6 = Net::Allocate {
        available: 1,
        ipv6: true,
        target: Some(TARGET),
        reverse: Some(DNS),
    };
    let choice = net::<Create>(&[], v6);
    let case = cx(&choice);
    let request = Create::request(PROJECT)?
        .with(Create::TAGS, &["edge"])?
        .with(Create::DESCRIPTION, "edge node")?
        .with(Create::SERVER_ID, SERVER)?
        .with(Create::IS_IPV6, true)?
        .with(Create::REVERSE, DNS)?;
    let client = case.client::<Create>(&[]);
    let prepared = ok(client.prepare(&request, case.intent));
    let mut storage = PlanStorage::new();
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    let mut unchecked = decision(Risk::BillableMutation);
    if let Decision::Confirm { remote, .. } = &mut unchecked {
        *remote = RemoteState::Unchecked;
    }
    assert!(prepared.review(unchecked, &mut storage).is_err());
    let pending = ip(IP, "updating", None, None).replace("192.0.2.10/32", "2001:db8:0:1::/64");
    let result = case.exchange(request,Method::Post,BASE,Some(&format!(
        r#"{{"project_id":"{PROJECT}","description":"edge node","tags":["edge"],"server_id":"{SERVER}","reverse":"{DNS}","is_ipv6":true}}"#)),&pending);
    assert_eq!(
        result
            .data()?
            .metal_lease(project(), Zone::FrPar1, IP, None, None)
            .err(),
        Some(Denied)
    );
    let item = ip(IP, "ready", None, None);
    let allocation = cx(&net::<Create>(&[], FREE)).exchange(
        Create::request(PROJECT)?
            .with_null(Create::SERVER_ID)?
            .with_null(Create::REVERSE)?,
        Method::Post,
        BASE,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","server_id":null,"reverse":null}}"#
        )),
        &item,
    );
    let _ = allocation
        .data()?
        .metal_lease(project(), Zone::FrPar1, IP, None, None)?;
    let _ = cx(&net::<Edit>(&[IP], Net::Edit { reverse: Some(DNS) })).exchange(
        Edit::request(IP)?
            .with(Edit::REVERSE, DNS)?
            .with(Edit::TAGS, &["edge"])?
            .with(Edit::DESCRIPTION, "edge node")?,
        Method::Patch,
        &format!("{BASE}/{IP}"),
        Some(r#"{"description":"edge node","tags":["edge"],"reverse":"node.example.test"}"#),
        &item,
    );
    let observed = lease(IP, None, None)?;
    let _ = cx(&net::<Delete>(&[IP], Net::Release(&observed))).exchange(
        Delete::request(IP)?,
        Method::Delete,
        &format!("{BASE}/{IP}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn allocation_and_release_are_never_inferred_from_an_id() -> Result<()> {
    let selection = net::<Create>(&[], FREE);
    let case = cx(&selection);
    case.rejects(&Create::request(OTHER)?, Scope);
    case.rejects(
        &Create::request(PROJECT)?.with(Create::IS_IPV6, true)?,
        Denied,
    );
    case.rejects(
        &Create::request(PROJECT)?.with(Create::REVERSE, DNS)?,
        Denied,
    );
    case.rejects(
        &Create::request(PROJECT)?.with(Create::SERVER_ID, SERVER)?,
        Denied,
    );
    case.rejects(
        &Create::request(PROJECT)?.with(Create::TAGS, &["a", "a"])?,
        Duplicate,
    );
    case.rejects(
        &Create::request(PROJECT)?.with(Create::DESCRIPTION, &"x".repeat(256))?,
        Limit,
    );
    let allocate = |available, target| Net::Allocate {
        available,
        ipv6: false,
        target,
        reverse: None,
    };
    cx(&net::<Create>(&[], allocate(0, None))).rejects(&Create::request(PROJECT)?, Limit);
    for used in [64, u32::MAX] {
        let target = MetalTarget { used, ..TARGET };
        cx(&net::<Create>(&[], allocate(1, Some(target)))).rejects(
            &Create::request(PROJECT)?.with(Create::SERVER_ID, SERVER)?,
            Limit,
        );
    }
    let attach = net::<Create>(&[], allocate(1, Some(TARGET)));
    cx(&attach).rejects(
        &Create::request(PROJECT)?.with(Create::SERVER_ID, OTHER)?,
        Denied,
    );
    cx(&attach).rejects(&Create::request(PROJECT)?, Denied);
    let set = net::<Edit>(&[IP], Net::Edit { reverse: None });
    cx(&set).rejects(&Edit::request(IP)?, Missing);
    cx(&set).rejects(&Edit::request(IP)?.with_null(Edit::REVERSE)?, Value);
    cx(&set).rejects(&Edit::request(IP)?.with(Edit::REVERSE, "foo.bar/")?, Value);
    cx(&set).rejects(&Edit::request(IP)?.with(Edit::REVERSE, DNS)?, Denied);
    for live in [lease(IP, Some(SERVER), None)?, lease(IP, None, Some(MAC))?] {
        cx(&net::<Delete>(&[IP], Net::Release(&live))).rejects(&Delete::request(IP)?, Denied);
    }
    let other = lease(OTHER, None, None)?;
    cx(&net::<Delete>(&[IP], Net::Release(&other))).rejects(&Delete::request(IP)?, Scope);
    cx(&review::<Delete>(&[IP])).rejects(&Delete::request(IP)?, Denied);
    Ok(())
}

#[test]
fn leases_cannot_be_obtained_from_unknown_or_unrelated_observations() -> Result<()> {
    for state in ["updating", "detaching", "error", "locked", "new_state"] {
        let result = get(IP, &ip(IP, state, None, None))?;
        assert_eq!(
            result
                .data()?
                .metal_lease(project(), Zone::FrPar1, IP, None, None)
                .err(),
            Some(Denied)
        );
    }
    let item = ip(IP, "attached", Some(SERVER), Some(MAC));
    let observation = get(IP, &item)?;
    let data = observation.data()?;
    for (account, zone, id, server, mac) in [
        (org(), Zone::FrPar1, IP, Some(SERVER), Some(MAC)),
        (project(), Zone::FrPar2, IP, Some(SERVER), Some(MAC)),
        (project(), Zone::FrPar1, OTHER, Some(SERVER), Some(MAC)),
        (project(), Zone::FrPar1, IP, None, Some(MAC)),
        (project(), Zone::FrPar1, IP, Some(OTHER), Some(MAC)),
        (project(), Zone::FrPar1, IP, Some(SERVER), None),
        (
            project(),
            Zone::FrPar1,
            IP,
            Some(SERVER),
            Some("02:00:5e:10:00:02"),
        ),
    ] {
        assert_eq!(
            data.metal_lease(account, zone, id, server, mac).err(),
            Some(Scope)
        );
    }
    for body in [
        item.replace("ready", "deleting"),
        item.replace("kvm", "future"),
    ] {
        let result = get(IP, &body)?;
        assert_eq!(
            result
                .data()?
                .metal_lease(project(), Zone::FrPar1, IP, Some(SERVER), Some(MAC))
                .err(),
            Some(Denied)
        );
    }
    Ok(())
}

#[test]
fn replies_are_scoped_and_treat_addresses_as_typed_data() -> Result<()> {
    let choice = review::<Get>(&[IP]);
    let case = cx(&choice);
    let item = ip(IP, "attached", Some(SERVER), Some(MAC));
    for (reply, error) in [
        (item.replace(IP, OTHER), Scope),
        (item.replace(ORG, OTHER), Scope),
        (item.replace(PROJECT, OTHER), Scope),
        (item.replace("fr-par-1", "fr-par-2"), Scope),
        (
            item.replace(&format!("ips/{IP}"), &format!("ips/{OTHER}")),
            Scope,
        ),
        (
            item.replace(
                &format!(r#""mac_address":{{"id":"{IP}""#),
                &format!(r#""mac_address":{{"id":"{OTHER}""#),
            ),
            Scope,
        ),
        (
            item.replace(
                r#""ready","zone":"fr-par-1""#,
                r#""ready","zone":"fr-par-2""#,
            ),
            Scope,
        ),
        (item.replace(SERVER, "invalid"), Value),
        (item.replace("attached", "ready"), Scope),
        (item.replace(DNS, "bad..example"), Value),
        (item.replace("edge node", &"x".repeat(256)), Limit),
        (item.replace("[\"edge\"]", "[\"edge\",\"edge\"]"), Duplicate),
        (ip(IP, "attached", None, None), Scope),
    ] {
        bad(case, Get::request(IP)?, &reply, error);
    }
    for raw in [
        "192.0.2.1/24",
        "192.0.2.1/032",
        "0.0.0.0/32",
        "127.0.0.1",
        "255.255.255.255",
        "ff02::/64",
        "2001:db8::1/64",
        "2001:db8::/75",
        "::/64",
        "bad",
    ] {
        bad(
            case,
            Get::request(IP)?,
            &item.replace("192.0.2.10/32", raw),
            Value,
        );
    }
    for raw in [
        "01:00:5e:00:00:01",
        "00:00:00:00:00:00",
        "ff:ff:ff:ff:ff:ff",
        "hh:00:00:00:00:01",
        "aa:bb",
        "aa-bb-cc-dd-ee-ff",
        "aa:bb:cc:dd:ee:0:",
    ] {
        bad(case, Get::request(IP)?, &item.replace(MAC, raw), Value);
    }
    Ok(())
}

#[test]
fn ownership_filters_and_metadata_cannot_be_ignored() -> Result<()> {
    let item = ip(IP, "attached", Some(SERVER), None);
    let choice = review::<List>(&[]);
    let case = cx(&choice);
    case.rejects(&List::request()?, Missing);
    let list = || List::request()?.with(List::PROJECT_ID, PROJECT);
    case.rejects(&list()?.with(List::STATUS, &["unknown"])?, Value);
    case.rejects(&list()?.with(List::SERVER_IDS, &["bad"])?, Value);
    case.rejects(&list()?.with(List::TAGS, &["x", "x"])?, Duplicate);
    case.rejects(&list()?.with(List::PAGE, 0)?, Value);
    for request in [
        list()?.with(List::TAGS, &["unmatched"])?,
        list()?.with(List::STATUS, &["ready"])?,
        list()?.with(List::SERVER_IDS, &[OTHER])?,
    ] {
        bad(case, request, &page("flexible_ips", &item), Scope);
    }
    let edit = net::<Edit>(&[IP], Net::Edit { reverse: None });
    for request in [
        Edit::request(IP)?.with(Edit::TAGS, &["other"])?,
        Edit::request(IP)?.with(Edit::DESCRIPTION, "other")?,
    ] {
        bad(cx(&edit), request, &item, Scope);
    }
    let allocate = net::<Create>(&[], FREE);
    bad(cx(&allocate), Create::request(PROJECT)?, &item, Scope);
    bad(
        cx(&allocate),
        Create::request(PROJECT)?,
        &ip(IP, "ready", None, None).replace("192.0.2.10/32", "2001:db8::/64"),
        Scope,
    );
    Ok(())
}

#[test]
fn explicit_organization_inventory_is_not_a_project_approval() -> Result<()> {
    let choice = MetalReview::for_operation::<List>(org(), Zone::FrPar1, &[]);
    let org_case = Case {
        account: org(),
        ..cx(&choice)
    };
    let list = || List::request()?.with(List::ORGANIZATION_ID, ORG);
    let item = ip(IP, "ready", None, None);
    one(org_case.exchange(
        list()?,
        Method::Get,
        &format!("{BASE}?organization_id={ORG}"),
        None,
        &page("flexible_ips", &item),
    ));
    bad(
        org_case,
        list()?,
        &page("flexible_ips", &item.replace(ORG, OTHER)),
        Scope,
    );
    org_case.rejects(&List::request()?, Missing);
    org_case.rejects(&List::request()?.with(List::PROJECT_ID, PROJECT)?, Scope);
    cx(&review::<List>(&[])).rejects(&list()?, Missing);
    let get = MetalReview::for_operation::<Get>(org(), Zone::FrPar1, &[IP]);
    Case {
        account: org(),
        ..cx(&get)
    }
    .rejects(&Get::request(IP)?, Scope);
    Ok(())
}
