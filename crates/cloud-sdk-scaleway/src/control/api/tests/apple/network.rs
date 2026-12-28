use super::*;

const NET: &str = "/apple-silicon/v1alpha1/zones/fr-par-1";

fn network_case() -> Case<'static> {
    Case {
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default(),
        ..case()
    }
}

fn net_review<O: Operation>(path: &'static [&'static str]) -> AppleReview<'static> {
    AppleReview::for_operation::<O>(project(), Zone::FrPar1, path)
}

fn change<'a>(review: &'a AppleReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().apple(review),
        ..network_case()
    }
}

fn link() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","project_id":"{}","server_id":"{}","private_network_id":"{}","#,
            r#""vlan":42,"status":"attached","ipam_ip_ids":["{}"]}}"#
        ),
        OTHER, PROJECT, ID, NETWORK, IP
    )
}

#[test]
fn associations_have_distinct_routes_and_repeated_ip_filters() -> Result<()> {
    let cx = network_case();
    let _ = cx.exchange(
        GetServerPrivateNetwork::request(ID, NETWORK)?,
        Method::Get,
        &format!("{NET}/servers/{ID}/private-networks/{NETWORK}"),
        None,
        &link(),
    );
    let list = ListServerPrivateNetworks::request()?
        .with(ListServerPrivateNetworks::SERVER_ID, ID)?
        .with(ListServerPrivateNetworks::PROJECT_ID, PROJECT)?
        .with(ListServerPrivateNetworks::IPAM_IP_IDS, &[IP, OTHER])?
        .with(ListServerPrivateNetworks::PAGE_SIZE, 8)?
        .with(ListServerPrivateNetworks::PAGE, 1)?;
    let path = format!(
        "{NET}/server-private-networks?page=1&page_size=8&server_id={ID}&project_id={PROJECT}&ipam_ip_ids={IP}&ipam_ip_ids={OTHER}"
    );
    let result = cx.exchange(
        list,
        Method::Get,
        &path,
        None,
        &format!(
            r#"{{"server_private_networks":[{}],"total_count":1}}"#,
            link()
        ),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    Ok(())
}

#[test]
fn reviewed_automatic_allocation_is_distinct_from_explicit_ips_and_removal() -> Result<()> {
    let path = format!("{NET}/servers/{ID}/private-networks");
    let add = net_review::<AddServerPrivateNetwork>(&[ID])
        .networks(&[])
        .addresses(&[(NETWORK, &[IP])]);
    let request = AddServerPrivateNetwork::request(ID, NETWORK)?
        .with(AddServerPrivateNetwork::IPAM_IP_IDS, &[IP])?;
    let _ = change(&add).exchange(
        request,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"private_network_id":"{NETWORK}","ipam_ip_ids":["{IP}"]}}"#
        )),
        &link(),
    );

    let replace = net_review::<SetServerPrivateNetworks>(&[ID])
        .networks(&[NETWORK])
        .addresses(&[(NETWORK, &[])])
        .effects(&[ReplaceNetworks, AutomaticAddress]);
    let auto = SetServerPrivateNetworks::request(ID, &[(NETWORK, Some(&[]))])?;
    let _ = change(&replace).exchange(
        auto,
        Method::Put,
        &path,
        Some(&format!(
            r#"{{"per_private_network_ipam_ip_ids":{{"{NETWORK}":[]}}}}"#
        )),
        &format!(
            r#"{{"server_private_networks":[{}]}}"#,
            link().replace(IP, RUNNER)
        ),
    );

    let delete = net_review::<DeleteServerPrivateNetwork>(&[ID, NETWORK]).networks(&[NETWORK]);
    let _ = change(&delete).exchange(
        DeleteServerPrivateNetwork::request(ID, NETWORK)?,
        Method::Delete,
        &format!("{path}/{NETWORK}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn omitted_addresses_allow_a_link_without_ipam_but_no_silent_reassignment() -> Result<()> {
    let path = format!("{NET}/servers/{ID}/private-networks");
    let add = net_review::<AddServerPrivateNetwork>(&[ID])
        .networks(&[])
        .addresses(&[(NETWORK, &[])]);
    let request = AddServerPrivateNetwork::request(ID, NETWORK)?;
    change(&add).rejects(&request, ContractError::Intent);
    let no_ips = link().replace(&format!(r#""{IP}""#), "");
    let _ = change(&add.effects(&[AutomaticAddress])).exchange(
        request,
        Method::Post,
        &path,
        Some(&format!(r#"{{"private_network_id":"{NETWORK}"}}"#)),
        &no_ips,
    );
    let explicit = add.addresses(&[(NETWORK, &[IP])]);
    let request = AddServerPrivateNetwork::request(ID, NETWORK)?
        .with(AddServerPrivateNetwork::IPAM_IP_IDS, &[IP])?;
    invalid::bad_change(
        change(&explicit),
        &request,
        Method::Post,
        &path,
        &format!(r#"{{"private_network_id":"{NETWORK}","ipam_ip_ids":["{IP}"]}}"#),
        &link().replace(IP, OTHER),
    )?;
    let replace = net_review::<SetServerPrivateNetworks>(&[ID])
        .networks(&[NETWORK])
        .addresses(&[(NETWORK, &[])])
        .effects(&[ReplaceNetworks, AutomaticAddress]);
    invalid::bad_change(
        change(&replace),
        &SetServerPrivateNetworks::request(ID, &[(NETWORK, Some(&[]))])?,
        Method::Put,
        &path,
        &format!(r#"{{"per_private_network_ipam_ip_ids":{{"{NETWORK}":[]}}}}"#),
        &format!(r#"{{"server_private_networks":[{no_ips}]}}"#),
    )?;
    Ok(())
}

#[test]
fn membership_deletion_and_auto_address_require_independent_review() -> Result<()> {
    use ContractError::{Duplicate, Intent as Denied, Limit, Value as Invalid};
    let add = net_review::<AddServerPrivateNetwork>(&[ID]).addresses(&[(NETWORK, &[IP])]);
    let request = AddServerPrivateNetwork::request(ID, NETWORK)?
        .with(AddServerPrivateNetwork::IPAM_IP_IDS, &[IP])?;
    change(&add).rejects(&request, Denied);
    change(&add.networks(&[NETWORK])).rejects(&request, Duplicate);
    change(&add.networks(&[OTHER, OTHER])).rejects(&request, Duplicate);
    change(&add.networks(&[
        ID,
        OTHER,
        PROJECT,
        ORG,
        OS_ID,
        RUNNER,
        IP,
        "99999999-9999-4999-8999-999999999999",
    ]))
    .rejects(&request, Limit);
    change(&add.networks(&[]).addresses(&[(NETWORK, &[OTHER])])).rejects(&request, Denied);
    change(&add.networks(&[])).rejects(
        &AddServerPrivateNetwork::request(ID, NETWORK)?
            .with(AddServerPrivateNetwork::IPAM_IP_IDS, &[IP, IP])?,
        Duplicate,
    );
    let delete = net_review::<DeleteServerPrivateNetwork>(&[ID, NETWORK]).networks(&[]);
    change(&delete).rejects(&DeleteServerPrivateNetwork::request(ID, NETWORK)?, Denied);
    let set = net_review::<SetServerPrivateNetworks>(&[ID])
        .networks(&[NETWORK])
        .addresses(&[(NETWORK, &[])]);
    let auto = SetServerPrivateNetworks::request(ID, &[(NETWORK, Some(&[]))])?;
    change(&set.effects(&[AutomaticAddress])).rejects(&auto, Denied);
    change(&set.effects(&[ReplaceNetworks])).rejects(&auto, Denied);
    let both = set.effects(&[ReplaceNetworks, AutomaticAddress]);
    change(&both).rejects(
        &SetServerPrivateNetworks::request(ID, &[(NETWORK, None)])?,
        Invalid,
    );
    change(&both.addresses(&[(NETWORK, &[IP]), (OTHER, &[IP])])).rejects(
        &SetServerPrivateNetworks::request(ID, &[(OTHER, Some(&[IP])), (NETWORK, Some(&[IP]))])?,
        Duplicate,
    );
    Ok(())
}

#[test]
fn attachment_ids_vlans_and_address_sets_must_not_collide() -> Result<()> {
    let cx = network_case();
    let get = GetServerPrivateNetwork::request(ID, NETWORK)?;
    let path = format!("{NET}/servers/{ID}/private-networks/{NETWORK}");
    for invalid in [
        link().replace(PROJECT, OTHER),
        link().replace(ID, OTHER),
        link().replace(NETWORK, OTHER),
        link().replace(":42,", ":4095,"),
        link().replace(":42,", ":0,"),
        link().replace(":42,", ":null,"),
        link().replace(IP, &format!(r#"{IP}","{IP}"#)),
    ] {
        cx.rejects_body(&get, &path, &invalid);
    }
    let list = ListServerPrivateNetworks::request()?
        .with(ListServerPrivateNetworks::PROJECT_ID, PROJECT)?
        .with(ListServerPrivateNetworks::SERVER_ID, ID)?;
    let path = format!("{NET}/server-private-networks?server_id={ID}&project_id={PROJECT}");
    let other = link().replace(OTHER, RUNNER).replace(NETWORK, OS_ID);
    for invalid in [
        other.replace(IP, ORG),
        other.replace(":42,", ":43,"),
        other
            .replace(":42,", ":43,")
            .replace(IP, ORG)
            .replace(OS_ID, NETWORK),
    ] {
        cx.rejects_body(
            &list,
            &path,
            &format!(
                r#"{{"server_private_networks":[{},{invalid}],"total_count":2}}"#,
                link()
            ),
        );
    }
    cx.rejects_body(
        &list,
        &path,
        &format!(
            r#"{{"server_private_networks":[{}],"total_count":9}}"#,
            link()
        ),
    );
    let mutating = net_review::<SetServerPrivateNetworks>(&[ID])
        .networks(&[NETWORK])
        .addresses(&[(NETWORK, &[IP])])
        .effects(&[ReplaceNetworks]);
    let request = SetServerPrivateNetworks::request(ID, &[(NETWORK, Some(&[IP]))])?;
    invalid::bad_change(
        change(&mutating),
        &request,
        Method::Put,
        &format!("{NET}/servers/{ID}/private-networks"),
        &format!(r#"{{"per_private_network_ipam_ip_ids":{{"{NETWORK}":["{IP}"]}}}}"#),
        r#"{"server_private_networks":[]}"#,
    )?;
    Ok(())
}
