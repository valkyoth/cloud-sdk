use super::*;
use vpn::*;

pub(super) fn connection() -> String {
    format!(
        r#"{{{},"status":"active","is_ipv6":false,"initiation_policy":"vpn_gateway","vpn_gateway_id":"{GATEWAY}","customer_gateway_id":"{CUSTOMER}","secret_id":"{REFERENCE}","secret_revision":2,"route_propagation_enabled":false,"tunnel_status_ipv4":"up","ikev2_ciphers":[{{"encryption":"aes256","integrity":"sha256","dh_group":"curve25519"}}],"esp_ciphers":[{{"encryption":"aes256gcm","dh_group":"curve25519"}}]}}"#,
        identity(TUNNEL)
    )
}

fn routed() -> String {
    connection().replace("\"status\"",&format!(r#""bgp_session_ipv4":{{"routing_policy_id":"{POLICY}","private_ip":"169.254.10.1/30","peer_private_ip":"169.254.10.2/30"}},"status""#))
}

pub(super) fn create<'a>(
    ike: &'a [&'a Record<'a, ConnectionCipherInput>],
    esp: &'a [&'a Record<'a, ConnectionCipherInput>],
) -> Result<Record<'a, CreateConnection>> {
    CreateConnection::request(CreateConnectionFields {
        project_id: PROJECT,
        name: "edge",
        is_ipv6: false,
        initiation_policy: "vpn_gateway",
        ikev2_ciphers: ike,
        esp_ciphers: esp,
        enable_route_propagation: false,
        vpn_gateway_id: GATEWAY,
        customer_gateway_id: CUSTOMER,
    })
}

#[test]
fn tunnel_creation_queries_and_removal() -> Result<()> {
    let path = format!("{VPN}/connections");
    let ike = ConnectionCipherInput::object()?
        .with(ConnectionCipherInput::ENCRYPTION, "aes256")?
        .with(ConnectionCipherInput::INTEGRITY, "sha256")?
        .with(ConnectionCipherInput::DH_GROUP, "curve25519")?;
    let esp = ConnectionCipherInput::object()?
        .with(ConnectionCipherInput::ENCRYPTION, "aes256gcm")?
        .with(ConnectionCipherInput::DH_GROUP, "curve25519")?;
    let policy = CreateConnectionRequestBgpConfig::object()?
        .with(CreateConnectionRequestBgpConfig::ROUTING_POLICY_ID, POLICY)?;
    let approved_create = review::<CreateConnection>(None)
        .tunnel(id(GATEWAY), id(CUSTOMER), false)
        .policies(Some(id(POLICY)), None);
    let response = format!(
        r#"{{"connection":{},"pre_shared_key":"fixture-only"}}"#,
        routed()
    );
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","name":"edge","is_ipv6":false,"initiation_policy":"vpn_gateway","#,
            r#""ikev2_ciphers":[{{"encryption":"aes256","integrity":"sha256","dh_group":"curve25519"}}],"#,
            r#""esp_ciphers":[{{"encryption":"aes256gcm","dh_group":"curve25519"}}],"#,
            r#""enable_route_propagation":false,"vpn_gateway_id":"{}","customer_gateway_id":"{}","#,
            r#""bgp_config_ipv4":{{"routing_policy_id":"{}"}}}}"#
        ),
        PROJECT, GATEWAY, CUSTOMER, POLICY
    );
    let result = approved(&approved_create.generate_secret()).exchange(
        create(&[&ike], &[&esp])?.with(CreateConnection::BGP_CONFIG_IPV4, &policy)?,
        Method::Post,
        &path,
        Some(&body),
        &response,
    );
    assert!(
        result
            .data()?
            .get(CreateConnectionResponse::PRE_SHARED_KEY)?
            .required()?
            .inspect(|s| s == "fixture-only")?
    );
    let secret = CreateConnectionRequestSecret::object()?
        .with(CreateConnectionRequestSecret::ID, REFERENCE)?
        .with(CreateConnectionRequestSecret::REVISION, 2)?;
    let _ = approved(&approved_create.secret(Some(id(REFERENCE)), Some(2))).exchange(
        create(&[&ike], &[&esp])?
            .with(CreateConnection::BGP_CONFIG_IPV4, &policy)?
            .with(CreateConnection::SECRET, &secret)?,
        Method::Post,
        &path,
        Some(&body.replace(
            "\"vpn_gateway_id\"",
            &format!(r#""secret":{{"id":"{REFERENCE}","revision":2}},"vpn_gateway_id""#),
        )),
        &format!(r#"{{"connection":{}}}"#, routed()),
    );
    let _ = cx().exchange(
        ListConnections::request()?
            .with(ListConnections::PROJECT_ID, PROJECT)?
            .with(ListConnections::ROUTING_POLICY_IDS, &[POLICY])?
            .with(ListConnections::VPN_GATEWAY_IDS, &[GATEWAY])?,
        Method::Get,
        &format!(
            "{path}?project_id={PROJECT}&routing_policy_ids={POLICY}&vpn_gateway_ids={GATEWAY}"
        ),
        None,
        &page("connections", &routed()),
    );
    let path = format!("{path}/{TUNNEL}");
    let result = cx().exchange(
        GetConnection::request(TUNNEL)?,
        Method::Get,
        &path,
        None,
        &routed().replace("active", "limited_connectivity"),
    );
    assert!(
        result
            .data()?
            .get(Connection::STATUS)?
            .required()?
            .inspect(|s| s == "limited_connectivity")?
    );
    let _ = approved(
        &review::<UpdateConnection>(Some(TUNNEL))
            .continuity()
            .secret(Some(id(REFERENCE)), Some(2)),
    )
    .exchange(
        UpdateConnection::request(TUNNEL)?
            .with(UpdateConnection::SECRET_ID, REFERENCE)?
            .with(UpdateConnection::SECRET_REVISION, 2)?,
        Method::Patch,
        &path,
        Some(&format!(
            r#"{{"secret_id":"{REFERENCE}","secret_revision":2}}"#
        )),
        &routed(),
    );
    let _ = approved(&review::<DeleteConnection>(Some(TUNNEL)).continuity()).exchange(
        DeleteConnection::request(TUNNEL)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn secret_manager_actions_and_propagation() -> Result<()> {
    let path = format!("{VPN}/connections/{TUNNEL}");
    let response = format!(r#"{{"connection":{}}}"#, routed());
    let secret = ChangeConnectionPskRequestSecret::object()?
        .with(ChangeConnectionPskRequestSecret::ID, REFERENCE)?
        .with(ChangeConnectionPskRequestSecret::REVISION, 2)?;
    let _ = approved(
        &review::<ChangeConnectionPsk>(Some(TUNNEL))
            .continuity()
            .secret(Some(id(REFERENCE)), Some(2)),
    )
    .exchange(
        ChangeConnectionPsk::request(TUNNEL, &secret)?,
        Method::Post,
        &format!("{path}/change-psk"),
        Some(&format!(
            r#"{{"secret":{{"id":"{REFERENCE}","revision":2}}}}"#
        )),
        &response,
    );
    let _ = approved(
        &review::<RenewConnectionPsk>(Some(TUNNEL))
            .continuity()
            .renew(Some(true)),
    )
    .exchange(
        RenewConnectionPsk::request(TUNNEL)?.with(RenewConnectionPsk::GENERATE_REVISION, true)?,
        Method::Post,
        &format!("{path}/renew-psk"),
        Some(r#"{"generate_revision":true}"#),
        &response.replace("\"secret_revision\":2", "\"secret_revision\":3"),
    );
    let body = format!(r#"{{"routing_policy_v4":"{POLICY}"}}"#);
    let _ = approved(
        &review::<SetRoutingPolicy>(Some(TUNNEL))
            .continuity()
            .policies(Some(id(POLICY)), None),
    )
    .exchange(
        SetRoutingPolicy::request(TUNNEL)?.with(SetRoutingPolicy::ROUTING_POLICY_V4, POLICY)?,
        Method::Post,
        &format!("{path}/set-routing-policy"),
        Some(&body),
        &routed(),
    );
    let _ = approved(&review::<EnableRoutePropagation>(Some(TUNNEL)).propagate()).exchange(
        EnableRoutePropagation::request(TUNNEL)?,
        Method::Post,
        &format!("{path}/enable-route-propagation"),
        Some("{}"),
        &routed().replace("enabled\":false", "enabled\":true"),
    );
    let _ = approved(&review::<DisableRoutePropagation>(Some(TUNNEL)).continuity()).exchange(
        DisableRoutePropagation::request(TUNNEL)?,
        Method::Post,
        &format!("{path}/disable-route-propagation"),
        Some("{}"),
        &routed(),
    );
    let _ = approved(
        &review::<DetachRoutingPolicy>(Some(TUNNEL))
            .continuity()
            .policies(Some(id(POLICY)), None),
    )
    .exchange(
        DetachRoutingPolicy::request(TUNNEL)?
            .with(DetachRoutingPolicy::ROUTING_POLICY_V4, POLICY)?,
        Method::Post,
        &format!("{path}/detach-routing-policy"),
        Some(&body),
        &connection(),
    );
    Ok(())
}
