use super::*;

use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::DeliveryPhase;

#[test]
fn dropped_billable_creation_requires_reconciliation() -> Result<()> {
    use link::CreateLink;
    let review = review::<CreateLink>(None).dedicated(id(POP), id(LINE), 1000);
    for local in [false, true] {
        let case = approved(&review);
        let request = CreateLink::request(PROJECT, "edge", POP, 1000)?
            .with(CreateLink::CONNECTION_ID, LINE)?;
        let client = case.client::<CreateLink>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut plan = ok(prepared.review(decision(Risk::BillableMutation), &mut storage));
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
fn renewal_rejects_misbound_results_and_scrubs_secrets() -> Result<()> {
    use vpn::RenewConnectionPsk;
    let r = review::<RenewConnectionPsk>(Some(TUNNEL))
        .renew(None)
        .continuity();
    let case = approved(&r);
    let req = RenewConnectionPsk::request(TUNNEL)?;
    let path = format!("{VPN}/connections/{TUNNEL}/renew-psk");
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expected = ExpectedRequest::new(Method::Post, ok(RequestTarget::new(&path)))
        .with_body(b"{}")
        .with_headers(ok(RequestHeaders::new(&headers)));
    let item = connections::connection();
    for (data, valid) in [
        (
            format!(r#"{{"connection":{item},"pre_shared_key":"fixture-only"}}"#),
            true,
        ),
        (
            format!(
                r#"{{"connection":{},"pre_shared_key":"fixture-only"}}"#,
                item.replace(PROJECT, ORG)
            ),
            false,
        ),
        (
            format!(
                r#"{{"connection":{},"pre_shared_key":"fixture-only"}}"#,
                item.replace(TUNNEL, GATEWAY)
            ),
            false,
        ),
        (
            format!(
                r#"{{"connection":{item},"pre_shared_key":"fixture-only","pre_shared_key":"duplicate"}}"#
            ),
            false,
        ),
        (
            format!(
                r#"{{"connection":{item},"pre_shared_key":"{}"}}"#,
                "x".repeat(1025)
            ),
            false,
        ),
    ] {
        let received = ResponseFixture::success(ok(FixtureBody::new(data.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(expected, received)];
        for mode in 0..3 {
            let client = case.client::<RenewConnectionPsk>(&exchanges);
            let prepared = client.prepare(&req, case.intent)?;
            let mut storage = PlanStorage::new();
            let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
            let mut handle = ok(plan.authorize(CLOCK()));
            let mut body = [1; 4096];
            let mut headers = [1; 1024];
            let result = match mode {
                0 => handle.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
                1 => send(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
                _ => ready(handle.execute_local_async(
                    &client,
                    &CLOCK,
                    WALL,
                    &mut body,
                    &mut headers,
                )),
            };
            assert!(client.transport.is_complete());
            assert_eq!(handle.delivery(), Delivery::Checked);
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
            assert!(!format!("{result:?}").contains("fixture-only"));
            if valid {
                assert!(result.is_ok());
            } else {
                assert!(matches!(result, Err(CallError::Decode(_))));
            }
            assert!(
                handle
                    .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                    .is_err()
            );
        }
    }
    Ok(())
}

#[test]
fn sensitive_reads_and_redacted_malformed_resources() -> Result<()> {
    let no_read = Case {
        intent: Intent::default(),
        ..cx()
    };
    no_read.rejects(
        &link::GetDedicatedConnection::request(LINE)?,
        ContractError::Intent,
    );
    no_read.rejects(&vpn::GetConnection::request(TUNNEL)?, ContractError::Intent);
    let list = link::ListLinks::request()?
        .with(link::ListLinks::PROJECT_ID, PROJECT)?
        .with(link::ListLinks::PARTNER_ID, PARTNER)?;
    let path = format!("{INTERLINK}/links?project_id={PROJECT}&partner_id={PARTNER}");
    let item = links::hosted();
    for wrong in [
        item.replace(PARTNER, LINE),
        item.replace("fr-par", "it-mil"),
        item.replace(PROJECT, ORG),
        item.replace(
            "\"partner\"",
            &format!(r#""self":{{"connection_id":"{LINE}"}},"partner""#),
        ),
        item.replace("\"1000\"", "0"),
        item.replace("\"partner\"", "\"no_host\""),
    ] {
        cx().rejects_body(&list, &path, &page("links", &wrong));
    }
    Ok(())
}

#[test]
fn unknown_cost_capacity_and_reserved_asn() -> Result<()> {
    use link::*;
    for mbps in [1, 25_001, u64::MAX] {
        let create = CreateLink::request(PROJECT, "edge", POP, mbps)?
            .with(CreateLink::PARTNER_ID, PARTNER)?;
        approved(&review::<CreateLink>(None).hosted(id(POP), id(PARTNER), mbps))
            .rejects(&create, ContractError::Value);
    }
    let create = CreateLink::request(PROJECT, "edge", POP, 1000)?
        .with(CreateLink::CONNECTION_ID, LINE)?
        .with(CreateLink::VLAN, 4095)?;
    approved(
        &review::<CreateLink>(None)
            .dedicated(id(POP), id(LINE), 1000)
            .peering(Some(4095), None),
    )
    .rejects(&create, ContractError::Value);
    for asn in [0, 12876, 65535, u32::MAX] {
        let request = vpn::CreateCustomerGateway::request(PROJECT, "edge", asn)?
            .with(vpn::CreateCustomerGateway::IPV4_PUBLIC, "192.0.2.1")?;
        approved(&review::<vpn::CreateCustomerGateway>(None).customer(
            Some("192.0.2.1"),
            None,
            Some(asn),
        ))
        .rejects(&request, ContractError::Value);
    }
    for addr in ["127.0.0.1", "10.0.1.1", "::1", "192.0.2.1/24"] {
        let request = vpn::CreateCustomerGateway::request(PROJECT, "edge", 64512)?
            .with(vpn::CreateCustomerGateway::IPV4_PUBLIC, addr)?;
        approved(&review::<vpn::CreateCustomerGateway>(None).customer(
            Some(addr),
            None,
            Some(64512),
        ))
        .rejects(&request, ContractError::Value);
    }
    let create = vpn::CreateCustomerGateway::request(PROJECT, "edge", 64512)?
        .with(vpn::CreateCustomerGateway::IPV4_PUBLIC, "192.0.2.1")?;
    approved(&review::<vpn::CreateCustomerGateway>(None).customer(
        Some("192.0.2.2"),
        None,
        Some(64512),
    ))
    .rejects(&create, ContractError::Scope);
    Ok(())
}

#[test]
fn tunnel_and_secret_choices_fail_closed() -> Result<()> {
    use vpn::*;
    let r = review::<CreateConnection>(None).tunnel(id(GATEWAY), id(CUSTOMER), false);
    let suite = ConnectionCipherInput::object()?
        .with(ConnectionCipherInput::ENCRYPTION, "aes256gcm")?
        .with(ConnectionCipherInput::DH_GROUP, "curve25519")?;
    let proposals = [&suite];
    let create = connections::create(&proposals, &proposals)?;
    approved(&r).rejects(&create, ContractError::Intent);
    approved(&r.generate_secret().tunnel(id(CUSTOMER), id(GATEWAY), false))
        .rejects(&create, ContractError::Scope);
    approved(&r.generate_secret())
        .rejects(&connections::create(&[], &proposals)?, ContractError::Limit);
    approved(&r.generate_secret()).rejects(
        &connections::create(&[&suite; 33], &proposals)?,
        ContractError::Limit,
    );
    approved(&r.generate_secret()).rejects(
        &connections::create(&[&suite; 2], &proposals)?,
        ContractError::Duplicate,
    );
    let group = ConnectionCipherInput::object()?
        .with(ConnectionCipherInput::ENCRYPTION, "unknown_encryption")?;
    approved(&r.generate_secret()).rejects(
        &connections::create(&[&group], &proposals)?,
        ContractError::Value,
    );
    let policy = r.generate_secret().policies(Some(id(POLICY)), None);
    for peer in ["169.254.10.1/30", "169.254.11.2/30"] {
        let config = CreateConnectionRequestBgpConfig::object()?
            .with(CreateConnectionRequestBgpConfig::ROUTING_POLICY_ID, POLICY)?
            .with(
                CreateConnectionRequestBgpConfig::PRIVATE_IP,
                "169.254.10.1/30",
            )?
            .with(CreateConnectionRequestBgpConfig::PEER_PRIVATE_IP, peer)?;
        approved(&policy).rejects(
            &connections::create(&proposals, &proposals)?
                .with(CreateConnection::BGP_CONFIG_IPV4, &config)?,
            ContractError::Combination,
        );
    }
    let secret = CreateConnectionRequestSecret::object()?
        .with(CreateConnectionRequestSecret::ID, REFERENCE)?
        .with(CreateConnectionRequestSecret::REVISION, 2)?;
    approved(&r.secret(Some(id(REFERENCE)), Some(1))).rejects(
        &create.with(CreateConnection::SECRET, &secret)?,
        ContractError::Scope,
    );
    let r = review::<RenewConnectionPsk>(Some(TUNNEL))
        .renew(Some(false))
        .continuity();
    approved(&r).rejects(
        &RenewConnectionPsk::request(TUNNEL)?.with(RenewConnectionPsk::GENERATE_REVISION, true)?,
        ContractError::Intent,
    );
    let empty = ChangeConnectionPskRequestSecret::object()?;
    approved(&review::<ChangeConnectionPsk>(Some(TUNNEL)).continuity()).rejects(
        &ChangeConnectionPsk::request(TUNNEL, &empty)?,
        ContractError::Missing,
    );
    let r = review::<UpdateConnection>(Some(TUNNEL)).continuity();
    approved(&r).rejects(
        &UpdateConnection::request(TUNNEL)?.with(UpdateConnection::SECRET_ID, REFERENCE)?,
        ContractError::Combination,
    );
    approved(&r).rejects(
        &UpdateConnection::request(TUNNEL)?.with(UpdateConnection::SECRET_REVISION, 0)?,
        ContractError::Value,
    );
    approved(&r).rejects(&UpdateConnection::request(TUNNEL)?, ContractError::Missing);
    Ok(())
}

#[test]
fn filters_limits_and_bgp_identity() -> Result<()> {
    use vpn::*;
    cx().rejects(
        &ListConnections::request()?
            .with(ListConnections::PROJECT_ID, PROJECT)?
            .with(ListConnections::VPN_GATEWAY_IDS, &[GATEWAY; 257])?,
        ContractError::Limit,
    );
    let r = review::<SetRoutingPolicy>(Some(TUNNEL))
        .policies(Some(id(POLICY)), None)
        .continuity();
    approved(&r).rejects(
        &SetRoutingPolicy::request(TUNNEL)?.with(SetRoutingPolicy::ROUTING_POLICY_V6, POLICY)?,
        ContractError::Scope,
    );
    approved(&r).rejects(
        &SetRoutingPolicy::request(TUNNEL)?,
        ContractError::Combination,
    );
    let item = connections::connection();
    let path = format!("{VPN}/connections/{TUNNEL}");
    for wrong in [
        item.replace(REFERENCE, ""),
        item.replace(CUSTOMER, GATEWAY),
        item.replace(
            "\"status\"",
            "\"pre_shared_key\":\"fixture-only\",\"status\"",
        ),
        item.replace("\"secret_revision\":2", "\"secret_revision\":0"),
    ] {
        cx().rejects_body(&GetConnection::request(TUNNEL)?, &path, &wrong);
    }
    Ok(())
}

#[test]
fn association_and_side_effects_are_independent() -> Result<()> {
    use link::*;
    let create =
        CreateLink::request(PROJECT, "edge", POP, 1000)?.with(CreateLink::PARTNER_ID, PARTNER)?;
    cx().rejects(&create, ContractError::Intent);
    let r = review::<CreateLink>(None);
    for wrong in [
        r.hosted(id(LINE), id(PARTNER), 1000),
        r.hosted(id(POP), id(LINE), 1000),
        r.hosted(id(POP), id(PARTNER), 100),
        r.dedicated(id(POP), id(PARTNER), 1000),
    ] {
        approved(&wrong).rejects(&create, ContractError::Scope);
    }
    approved(&r.hosted(id(POP), id(PARTNER), 1000)).rejects(
        &create.with(CreateLink::VLAN, 42)?,
        ContractError::Combination,
    );
    approved(&review::<DeleteLink>(Some(LINK)))
        .rejects(&DeleteLink::request(LINK)?, ContractError::Intent);
    approved(&review::<EnableRoutePropagation>(Some(LINK))).rejects(
        &EnableRoutePropagation::request(LINK)?,
        ContractError::Intent,
    );
    approved(&review::<AttachVpc>(Some(LINK)).peer(id(POP)))
        .rejects(&AttachVpc::request(LINK, NETWORK)?, ContractError::Scope);
    cx().rejects(&ListLinks::request()?, ContractError::Scope);
    cx().rejects(
        &ListLinks::request()?
            .with(ListLinks::PROJECT_ID, PROJECT)?
            .with(ListLinks::KIND, "self_hosted")?
            .with(ListLinks::PARTNER_ID, PARTNER)?,
        ContractError::Combination,
    );
    cx().rejects(
        &ListLinks::request()?.with(ListLinks::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    cx().rejects(
        &ListLinks::request()?
            .with(ListLinks::PROJECT_ID, PROJECT)?
            .with(ListLinks::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    Ok(())
}
