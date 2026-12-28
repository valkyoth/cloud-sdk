use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::DeliveryPhase;

#[test]
fn legacy_paths_and_wrong_parent_are_not_v2_evidence() -> Result<()> {
    let client = cx().client::<GetGateway>(&[]);
    let v1 = ok(RequestTarget::new("/vpc-gw/v1/zones/fr-par-1/gateways"));
    assert!(client.destination().bind(v1).is_err());
    assert!(GetGateway::route(Locality::Global).is_err());
    let list = ListGatewayNetworks::request()?.with(ListGatewayNetworks::GATEWAY_IDS, &[G, NET])?;
    let ids = [id(G), id(NET)];
    let base = review::<ListGatewayNetworks>(None);
    let case = Case {
        intent: cx().intent.public_gateway(base.gateway_ids(&ids)),
        ..cx()
    };
    let path = format!("{ROOT}/gateway-networks?gateway_ids={G}&gateway_ids={NET}");
    approved(review::<ListGatewayNetworks>(Some(G))).rejects(&list, ContractError::Scope);
    case.rejects_body(
        &list,
        &path,
        &format!(
            r#"{{"gateway_networks":[{}],"total_count":1}}"#,
            network().replace(G, IP_ID)
        ),
    );
    let _ = case.exchange(
        list,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"gateway_networks":[{}],"total_count":1}}"#, network()),
    );
    Ok(())
}

#[test]
fn upgrade_cancellation_preserves_uncertain_delivery() -> Result<()> {
    for local in [false, true] {
        let cx = approved(review::<UpgradeGateway>(Some(G)));
        let client = cx.client::<UpgradeGateway>(&[]);
        let request = UpgradeGateway::request(G)?;
        let prepared = client.prepare(&request, cx.intent)?;
        prepared.inspect(|_, _, body| assert_eq!(body, Some(b"{}".as_slice())))?;
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut plan = ok(prepared.review(decision(Risk::BillableDestructive), &mut storage));
        let mut handle = ok(plan.authorize(CLOCK()));
        let mut body = [1; 512];
        let mut headers = [1; 512];
        if local {
            drop(handle.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            handle.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(handle.reconcile(Resolution::Partial));
        assert_eq!(handle.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(
            handle
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn scope_and_independent_effects_gate_changes() -> Result<()> {
    assert!(core::mem::size_of::<GatewayReview<'_>>() <= 128);
    cx().rejects(&ListGateways::request()?, ContractError::Scope);
    cx().rejects(
        &ListIPs::request()?.with(ListIPs::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    cx().rejects(&DeleteIP::request(IP_ID)?, ContractError::Intent);
    approved(review::<DeleteIP>(Some(G))).rejects(&DeleteIP::request(IP_ID)?, ContractError::Scope);
    let no_release = approved(review::<DeleteGateway>(Some(G)));
    no_release.rejects(&DeleteGateway::request(G, true)?, ContractError::Intent);
    no_release.rejects(&UpgradeGateway::request(G)?, ContractError::Intent);
    let zone = Case {
        locality: Locality::Zonal(Zone::FrPar2),
        ..no_release
    };
    zone.rejects(&DeleteGateway::request(G, false)?, ContractError::Scope);
    let ip = approved(review::<UpdateIP>(Some(IP_ID)));
    ip.rejects(
        &UpdateIP::request(IP_ID)?.with(UpdateIP::GATEWAY_ID, "")?,
        ContractError::Intent,
    );
    ip.rejects(
        &UpdateIP::request(IP_ID)?.with(UpdateIP::GATEWAY_ID, "bad")?,
        ContractError::Value,
    );
    ip.rejects(
        &UpdateIP::request(IP_ID)?.with(UpdateIP::REVERSE, "https://bad")?,
        ContractError::Value,
    );
    ip.rejects(&UpdateIP::request(IP_ID)?, ContractError::Missing);

    let review = review::<CreateGatewayNetwork>(Some(G)).peer(id(NET));
    approved(review).rejects(
        &CreateGatewayNetwork::request(G, NET, true, true)?,
        ContractError::Intent,
    );
    approved(review.advertise_default_route()).rejects(
        &CreateGatewayNetwork::request(G, NET, false, true)?,
        ContractError::Combination,
    );
    approved(review).rejects(
        &CreateGatewayNetwork::request(G, NET, true, false)?
            .with(CreateGatewayNetwork::IPAM_IP_ID, IP_ID)?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn widening_and_port_bounds() -> Result<()> {
    let cx = approved(review::<UpdateGateway>(Some(G)).bastion(false));
    cx.rejects(
        &UpdateGateway::request(G)?.with(UpdateGateway::ENABLE_BASTION, true)?,
        ContractError::Intent,
    );
    cx.rejects(
        &UpdateGateway::request(G)?.with(UpdateGateway::ENABLE_SMTP, true)?,
        ContractError::Intent,
    );
    for port in [0, 1023, 60000, 61000, 65536] {
        cx.rejects(
            &UpdateGateway::request(G)?.with(UpdateGateway::BASTION_PORT, port)?,
            ContractError::Value,
        );
    }
    let add = approved(review::<AddBastionAllowedIPs>(Some(G)).bastion(false));
    let remove = approved(review::<DeleteBastionAllowedIPs>(Some(G)));
    add.rejects(
        &AddBastionAllowedIPs::request(G, "0.0.0.0/0")?,
        ContractError::Intent,
    );
    for range in [
        "192.0.2.1/24",
        "192.0.2.0/33",
        "::/0",
        "192.0.2.1/32/extra",
        "1.2.3.4%2F32",
        "0.0.0.0/1e0",
        "192.0.2.0/24/..",
        "192.0.2.0/24?x=y",
        "192.0.2.0/24%2Fextra",
    ] {
        remove.rejects(
            &DeleteBastionAllowedIPs::request(G, range)?,
            ContractError::Value,
        );
        add.rejects(
            &AddBastionAllowedIPs::request(G, range)?,
            ContractError::Value,
        );
    }
    let set = approved(
        review::<SetBastionAllowedIPs>(Some(G))
            .replace_all()
            .bastion(false),
    );
    set.rejects(
        &SetBastionAllowedIPs::request(G, &["0.0.0.0/1", "128.0.0.0/1"])?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn decoded_identity_zone_parent_and_dhcp_checks() -> Result<()> {
    let path = format!("{ROOT}/gateways/{G}");
    for wrong in [
        gateway().replace(PROJECT, ORG),
        gateway().replace(G, IP_ID),
        gateway().replace("fr-par-1", "fr-par-2"),
    ] {
        cx().rejects_body(&GetGateway::request(G)?, &path, &wrong);
    }
    let link = approved(review::<GetGatewayNetwork>(Some(LINK)));
    link.rejects_body(
        &GetGatewayNetwork::request(LINK)?,
        &format!("{ROOT}/gateway-networks/{LINK}"),
        &network().replace(r#""status""#, r#""dhcp_id":"old","status""#),
    );
    Ok(())
}
