use super::*;
use crate::control::baremetal::{v1::private_network as old, v3::private_network as current};

const NET: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const MAP: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const V1: &str = "/baremetal/v1/zones/fr-par-2";
const V3: &str = "/baremetal/v3/zones/fr-par-1";
const AUTO: MetalInterface<'_> = MetalInterface {
    network: NET,
    ips: &[],
};
const STATIC: MetalInterface<'_> = MetalInterface {
    network: NET,
    ips: &[IP],
};

fn legacy<'a, O: Operation>(path: &'a [&'a str], action: Change<'a>) -> MetalReview<'a> {
    MetalReview::for_operation::<O>(project(), Zone::FrPar2, path).change(action)
}

fn paris2<'a>(selection: &'a MetalReview<'a>) -> Case<'a> {
    Case {
        locality: Locality::Zonal(Zone::FrPar2),
        ..cx(selection)
    }
}

fn mapping(v3: bool) -> String {
    let extra = if v3 {
        format!(r#","ipam_ip_ids":["{IP}"]"#)
    } else {
        String::new()
    };
    let id = if v3 { MAP } else { NET };
    format!(
        r#"{{"id":"{id}","project_id":"{PROJECT}","server_id":"{SERVER}","private_network_id":"{NET}","vlan":42,"status":"attached","created_at":"2025-01-01T12:00:00Z","updated_at":null{extra}}}"#
    )
}

fn rows(item: &str) -> String {
    format!(r#"{{"server_private_networks":[{item}]}}"#)
}

#[test]
fn legacy_paths_and_complete_replacement() -> Result<()> {
    use old::{
        AddServerPrivateNetwork as Add, DeleteServerPrivateNetwork as Delete,
        ListServerPrivateNetworks as List, SetServerPrivateNetworks as Set,
    };
    let item = mapping(false);
    let list = List::request()?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 2)?
        .with(List::ORDER_BY, "created_at_desc")?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::SERVER_ID, SERVER)?
        .with(List::PRIVATE_NETWORK_ID, NET)?;
    one(paris2(&legacy::<List>(&[],Change::Observe)).exchange(
        list,Method::Get,&format!("{V1}/server-private-networks?order_by=created_at_desc&page=1&page_size=2&server_id={SERVER}&private_network_id={NET}&project_id={PROJECT}"),
        None,&page("server_private_networks",&item)));
    let url = format!("{V1}/servers/{SERVER}/private-networks");
    let add = Change::Network(Net::Add {
        current: &[],
        interface: AUTO,
    });
    let _ = paris2(&legacy::<Add>(&[SERVER], add)).exchange(
        Add::request(SERVER, NET)?,
        Method::Post,
        &url,
        Some(&format!(r#"{{"private_network_id":"{NET}"}}"#)),
        &item,
    );
    let set = Change::Network(Net::Replace {
        current: &[OTHER],
        interfaces: &[AUTO],
    });
    let _ = paris2(&legacy::<Set>(&[SERVER], set)).exchange(
        Set::request(SERVER, &[NET])?,
        Method::Put,
        &url,
        Some(&format!(r#"{{"private_network_ids":["{NET}"]}}"#)),
        &rows(&item),
    );
    let remove = Change::Network(Net::Remove { current: &[NET] });
    let _ = paris2(&legacy::<Delete>(&[SERVER, NET], remove)).exchange(
        Delete::request(SERVER, NET)?,
        Method::Delete,
        &format!("{url}/{NET}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn v3_ipam_paths_static_and_automatic() -> Result<()> {
    use current::{
        AddServerPrivateNetwork as Add, DeleteServerPrivateNetwork as Delete,
        ListServerPrivateNetworks as List, SetServerPrivateNetworks as Set,
    };
    let item = mapping(true);
    let list = List::request()?
        .with(List::ORDER_BY, "updated_at_asc")?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::IPAM_IP_IDS, &[IP, OTHER])?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 2)?
        .with(List::SERVER_ID, SERVER)?;
    one(cx(&review::<List>(&[])).exchange(
        list,Method::Get,&format!("{V3}/server-private-networks?order_by=updated_at_asc&page=1&page_size=2&server_id={SERVER}&project_id={PROJECT}&ipam_ip_ids={IP}&ipam_ip_ids={OTHER}"),
        None,&page("server_private_networks",&item)));
    let url = format!("{V3}/servers/{SERVER}/private-networks");
    let add = Net::Add {
        current: &[],
        interface: STATIC,
    };
    let _ = cx(&net::<Add>(&[SERVER], add)).exchange(
        Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[IP])?,
        Method::Post,
        &url,
        Some(&format!(
            r#"{{"private_network_id":"{NET}","ipam_ip_ids":["{IP}"]}}"#
        )),
        &item,
    );
    let set = Net::Replace {
        current: &[OTHER],
        interfaces: &[STATIC],
    };
    let _ = cx(&net::<Set>(&[SERVER], set)).exchange(
        Set::request(SERVER, &[(NET, Some(&[IP]))])?,
        Method::Put,
        &url,
        Some(&format!(
            r#"{{"per_private_network_ipam_ip_ids":{{"{NET}":["{IP}"]}}}}"#
        )),
        &rows(&item),
    );
    let auto = Net::Replace {
        current: &[],
        interfaces: &[AUTO],
    };
    let _ = cx(&net::<Set>(&[SERVER], auto)).exchange(
        Set::request(SERVER, &[(NET, Some(&[]))])?,
        Method::Put,
        &url,
        Some(&format!(
            r#"{{"per_private_network_ipam_ip_ids":{{"{NET}":[]}}}}"#
        )),
        &rows(&item),
    );
    let remove = Net::Remove { current: &[NET] };
    let _ = cx(&net::<Delete>(&[SERVER, NET], remove)).exchange(
        Delete::request(SERVER, NET)?,
        Method::Delete,
        &format!("{url}/{NET}"),
        None,
        "",
    );
    let clear = Net::Replace {
        current: &[NET],
        interfaces: &[],
    };
    let _ = cx(&net::<Set>(&[SERVER], clear)).exchange(
        Set::request(SERVER, &[])?,
        Method::Put,
        &url,
        Some(r#"{"per_private_network_ipam_ip_ids":{}}"#),
        &rows(""),
    );
    Ok(())
}

#[test]
fn same_zone_does_not_make_versions_interchangeable() -> Result<()> {
    use current::ListServerPrivateNetworks as New;
    use old::ListServerPrivateNetworks as Old;
    assert!(Old::route(Locality::Zonal(Zone::FrPar1)).is_err());
    assert!(New::route(Locality::Zonal(Zone::FrPar1)).is_ok());
    let p1 = legacy::<Old>(&[], Change::Observe);
    let p3 = legacy::<New>(&[], Change::Observe);
    paris2(&p1).rejects(&New::request()?.with(New::PROJECT_ID, PROJECT)?, Denied);
    paris2(&p3).rejects(&Old::request()?.with(Old::PROJECT_ID, PROJECT)?, Denied);
    cx(&p3).rejects(&New::request()?.with(New::PROJECT_ID, PROJECT)?, Scope);
    paris2(&p1).rejects(&Old::request()?, Missing);
    paris2(&p3).rejects(&New::request()?.with(New::PROJECT_ID, OTHER)?, Scope);
    paris2(&p3).rejects(
        &New::request()?
            .with(New::PROJECT_ID, PROJECT)?
            .with(New::PAGE_SIZE, 101)?,
        Limit,
    );
    paris2(&p3).rejects(
        &New::request()?
            .with(New::PROJECT_ID, PROJECT)?
            .with(New::IPAM_IP_IDS, &[IP, IP])?,
        Duplicate,
    );
    let mut switched = paris2(&p1);
    switched.intent = switched.intent.metal(&p3);
    switched.rejects(&Old::request()?.with(Old::PROJECT_ID, PROJECT)?, Denied);
    Ok(())
}

#[test]
fn adding_and_removing_require_fresh_membership() -> Result<()> {
    use current::{AddServerPrivateNetwork as Add, DeleteServerPrivateNetwork as Remove};
    let request = Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[IP])?;
    for (current, error) in [
        (&[NET][..], Duplicate),
        (&[OTHER, OTHER], Duplicate),
        (&["bad"], Value),
        (
            &[PROJECT, ORG, OFFER, OPTION, KEY, SETTING, OS, OTHER],
            Limit,
        ),
        (&[NET; 9], Limit),
    ] {
        cx(&net::<Add>(
            &[SERVER],
            Net::Add {
                current,
                interface: STATIC,
            },
        ))
        .rejects(&request, error);
    }
    let approved = net::<Add>(
        &[SERVER],
        Net::Add {
            current: &[],
            interface: STATIC,
        },
    );
    let case = cx(&approved);
    case.rejects(&Add::request(SERVER, NET)?, Denied);
    case.rejects(&Add::request(SERVER, OTHER)?, Denied);
    case.rejects(&Add::request(OTHER, NET)?, Scope);
    case.rejects(
        &Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[OTHER])?,
        Denied,
    );
    case.rejects(
        &Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[IP, IP])?,
        Duplicate,
    );
    case.rejects(
        &Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[IP; 65])?,
        Limit,
    );
    let absent = net::<Remove>(&[SERVER, NET], Net::Remove { current: &[OTHER] });
    cx(&absent).rejects(&Remove::request(SERVER, NET)?, Denied);
    cx(&review::<Remove>(&[SERVER, NET])).rejects(&Remove::request(SERVER, NET)?, Denied);
    Ok(())
}

#[test]
fn destructive_replacement_rejects_ambiguous_ipam_choices() -> Result<()> {
    use current::SetServerPrivateNetworks as Set;
    let selection = net::<Set>(
        &[SERVER],
        Net::Replace {
            current: &[OTHER],
            interfaces: &[STATIC],
        },
    );
    let case = cx(&selection);
    case.rejects(&Set::request(SERVER, &[(NET, None)])?, Value);
    case.rejects(&Set::request(SERVER, &[(NET, Some(&[]))])?, Denied);
    case.rejects(&Set::request(SERVER, &[])?, Denied);
    case.rejects(&Set::request(SERVER, &[(OTHER, Some(&[IP]))])?, Denied);
    case.rejects(&Set::request(SERVER, &[(NET, Some(&[IP; 65]))])?, Limit);
    assert_eq!(
        Set::request(SERVER, &[(NET, None), (NET, None)]).err(),
        Some(Duplicate)
    );
    let reused = [
        STATIC,
        MetalInterface {
            network: OTHER,
            ips: &[IP],
        },
    ];
    let choice = Net::Replace {
        current: &[],
        interfaces: &reused,
    };
    cx(&net::<Set>(&[SERVER], choice)).rejects(
        &Set::request(SERVER, &[(NET, Some(&[IP])), (OTHER, Some(&[IP]))])?,
        Duplicate,
    );
    let clear = net::<Set>(
        &[SERVER],
        Net::Replace {
            current: &[],
            interfaces: &[],
        },
    );
    cx(&clear).rejects(&Set::request(SERVER, &[])?, Missing);
    let empty = net::<Set>(
        &[SERVER],
        Net::Replace {
            current: &[],
            interfaces: &[AUTO; 9],
        },
    );
    cx(&empty).rejects(&Set::request(SERVER, &[])?, Limit);
    let old = Change::Network(Net::Replace {
        current: &[OTHER],
        interfaces: &[STATIC],
    });
    paris2(&legacy::<old::SetServerPrivateNetworks>(&[SERVER], old)).rejects(
        &old::SetServerPrivateNetworks::request(SERVER, &[NET])?,
        Denied,
    );
    Ok(())
}

#[test]
fn association_scope_vlan_and_ipam_are_checked_on_receipt() -> Result<()> {
    use current::{
        AddServerPrivateNetwork as Add, ListServerPrivateNetworks as List,
        SetServerPrivateNetworks as Set,
    };
    let item = mapping(true);
    let add = net::<Add>(
        &[SERVER],
        Net::Add {
            current: &[],
            interface: STATIC,
        },
    );
    for (reply, error) in [
        (item.replace(SERVER, OTHER), Scope),
        (item.replace(PROJECT, OTHER), Scope),
        (item.replace(NET, OTHER), Scope),
        (item.replace(IP, OTHER), Scope),
        (item.replace(MAP, "broken"), Value),
        (item.replace("]", " ,\"invalid\"]"), Value),
        (item.replace(":42", ":0"), Value),
        (item.replace(":42", ":4095"), Value),
        (item.replace("null", r#""2024-12-31T12:00:00Z""#), Value),
        (item.replace(IP, &format!(r#"{IP}","{IP}"#)), Duplicate),
    ] {
        bad(
            cx(&add),
            Add::request(SERVER, NET)?.with(Add::IPAM_IP_IDS, &[IP])?,
            &reply,
            error,
        );
    }
    let list = review::<List>(&[]);
    for (row, error) in [
        (item.replace(IP, OTHER), Scope),
        (format!("{item},{item}"), Duplicate),
        (format!("{item},{}", item.replace(MAP, OTHER)), Duplicate),
        (
            format!("{item},{}", item.replace(MAP, OTHER).replace(NET, OS)),
            Duplicate,
        ),
        (
            format!("{item},{}", item.replace(MAP, OTHER).replace(SERVER, OS)),
            Duplicate,
        ),
    ] {
        let reply = page("server_private_networks", &row).replace("count\":1", "count\":2");
        bad(
            cx(&list),
            List::request()?
                .with(List::PROJECT_ID, PROJECT)?
                .with(List::IPAM_IP_IDS, &[IP])?,
            &reply,
            error,
        );
    }
    let set = net::<Set>(
        &[SERVER],
        Net::Replace {
            current: &[],
            interfaces: &[STATIC],
        },
    );
    for reply in [rows(""), rows(&item.replace(NET, OTHER))] {
        bad(
            cx(&set),
            Set::request(SERVER, &[(NET, Some(&[IP]))])?,
            &reply,
            Scope,
        );
    }
    use old::ListServerPrivateNetworks as Old;
    bad(
        paris2(&legacy::<Old>(&[], Change::Observe)),
        Old::request()?.with(Old::PROJECT_ID, PROJECT)?,
        &page("server_private_networks", &item),
        ContractError::Route,
    );
    Ok(())
}
