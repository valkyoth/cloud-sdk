use super::*;

pub(super) fn network() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","srn":"srn://iot-hub.scw.eu/regions/fr-par/networks/{}","region":"fr-par","#,
            r#""hub_id":"{}","name":"bridge","type":"rest","topic_prefix":"south/","endpoint":"https://rest.iot.fr-par.scw.cloud"}}"#
        ),
        NETWORK, NETWORK, HUB
    )
}

#[test]
fn scoped_bridges_and_one_time_secret() -> Result<()> {
    let path = format!("{BASE}/networks");
    let list = ListNetworks::request()?
        .with(ListNetworks::HUB_ID, HUB)?
        .with(ListNetworks::NAME, "bridge")?
        .with(ListNetworks::TOPIC_PREFIX, "south/")?
        .with(ListNetworks::PAGE_SIZE, 2)?
        .with(ListNetworks::PAGE, 1)?
        .with(ListNetworks::ORDER_BY, "type_asc")?;
    let result = cx(&approved::<ListNetworks>(Action::InspectHub)).exchange(
        list, Method::Get,&format!("{path}?page=1&page_size=2&order_by=type_asc&name=bridge&hub_id={HUB}&topic_prefix=south%2F"),
        None,&page("networks",&network()));
    assert_eq!(result.page().and_then(Page::total), Some(1));
    for (kind, prefix, scope) in [
        ("rest", "south/", Prefix::Limited("south/")),
        ("sigfox", "", Prefix::EntireHub),
    ] {
        let issue = Action::Bridge {
            name: "bridge",
            kind,
            prefix: scope,
            existing: 2,
        };
        let request = CreateNetwork::request("bridge", kind, HUB, prefix)?;
        cx(&approved::<CreateNetwork>(issue)).rejects(&request, ContractError::Intent);
        let item = network().replace("rest", kind).replace("south/", prefix);
        let response = cx(&review::<CreateNetwork>(issue, Credentials::IssueNetwork)).exchange(
            request,
            Method::Post,
            &path,
            Some(&format!(
                r#"{{"name":"bridge","type":"{kind}","hub_id":"{HUB}","topic_prefix":"{prefix}"}}"#
            )),
            &format!(r#"{{"network":{item},"secret":"fixture-only"}}"#),
        );
        assert!(
            response
                .with_network_secret(id(HUB), |id, key| id == NETWORK && key == "fixture-only")?
        );
    }
    let path = format!("{path}/{NETWORK}");
    let result = cx(&approved::<GetNetwork>(Action::InspectNetwork(id(NETWORK)))).exchange(
        GetNetwork::request(NETWORK)?,
        Method::Get,
        &path,
        None,
        &network(),
    );
    let current = result.data()?;
    let delete = Action::DestroyNetwork(&current);
    let foreign = Review::new::<DeleteNetwork>(
        project(),
        Region::FrPar,
        Some(id(OTHER)),
        delete,
        Credentials::None,
    );
    cx(&foreign).rejects(&DeleteNetwork::request(NETWORK)?, ContractError::Scope);
    let _ = cx(&approved::<DeleteNetwork>(delete)).exchange(
        DeleteNetwork::request(NETWORK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn no_implicit_widening_or_retargeted_network() -> Result<()> {
    for (prefix, existing, error) in [
        ("", 1, ContractError::Value),
        ("#", 1, ContractError::Value),
        ("site/+", 1, ContractError::Value),
        ("lab", 100, ContractError::Limit),
    ] {
        let action = Action::Bridge {
            name: "bridge",
            kind: "rest",
            prefix: Prefix::Limited(prefix),
            existing,
        };
        cx(&review::<CreateNetwork>(action, Credentials::IssueNetwork)).rejects(
            &CreateNetwork::request("bridge", "rest", HUB, prefix)?,
            error,
        );
    }
    let item = network();
    let get = approved::<GetNetwork>(Action::InspectNetwork(id(NETWORK)));
    for invalid in [
        item.replace(HUB, OTHER),
        item.replace(".cloud", ".cloud.invalid"),
        item.replace("https://", "http://"),
        item.replace("https://", "https://user@"),
        item.replace("rest.iot", "sigfox.iot"),
        item.replace("south/", "+/"),
        item.replace("\"name\"", r#""secret":"protected","name""#),
    ] {
        cx(&get).rejects_body(
            &GetNetwork::request(NETWORK)?,
            &format!("{BASE}/networks/{NETWORK}"),
            &invalid,
        );
    }
    Ok(())
}
