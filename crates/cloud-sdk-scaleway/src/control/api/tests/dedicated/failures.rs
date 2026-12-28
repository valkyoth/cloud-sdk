use super::*;

fn invalid<O: Operation>(access: Access, req: Record<'_, O>, error: ContractError) {
    let checked = review(access, &req);
    case(access, &checked).rejects(&req, error);
}

fn refuses<O: Operation>(access: Access, req: Record<'_, O>, path: &str, data: &str) {
    let checked = review(access, &req);
    case(access, &checked).rejects_body(&req, path, data);
}

#[test]
fn no_implicit_entitlement_or_consent_and_no_carried_approval() -> Result<()> {
    let req = api::GetRescue::request(42)?;
    let checked = review(Access::Phoenix, &req);
    let valid = case(Access::Phoenix, &checked);
    for intent in [
        Intent::default().dedicated(&checked),
        Intent::default().sensitive(),
        valid.intent.accept_contract(),
        valid.intent.dedicated(&DedicatedReview::default()),
    ] {
        Case { intent, ..valid }.rejects(&req, ContractError::Intent);
    }
    valid.rejects(&api::GetRescue::request(43)?, ContractError::Intent);
    valid.rejects(&api::GetServer::request(42)?, ContractError::Intent);
    Case {
        locality: Locality::Zonal(Zone::FrPar2),
        ..valid
    }
    .rejects(&req, ContractError::Intent);
    Case {
        account: org(),
        ..valid
    }
    .rejects(&req, ContractError::Intent);
    assert!(api::GetServer::route(Locality::Global).is_err());
    assert!(virtual_server::GetServer::route(locality(Access::Phoenix)).is_err());

    let vps = virtual_server::GetServer::request("42")?;
    let checked = review(Access::Vps, &vps);
    let cx = case(Access::Vps, &checked);
    Case {
        intent: Intent::default().sensitive().dedicated(&checked),
        ..cx
    }
    .rejects(&vps, ContractError::Intent);
    Case {
        intent: Intent::default().experimental().dedicated(&checked),
        ..cx
    }
    .rejects(&vps, ContractError::Intent);
    invalid(
        Access::RpnV1,
        v2::GetRpnV2Group::request(6)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn filters_and_identifiers_cannot_widen_scope() -> Result<()> {
    use api::*;
    invalid(
        Access::Phoenix,
        GetServer::request(0)?,
        ContractError::Value,
    );
    invalid(
        Access::Phoenix,
        ListServers::request()?,
        ContractError::Scope,
    );
    invalid(
        Access::Phoenix,
        ListServers::request()?.with(ListServers::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    invalid(
        Access::Phoenix,
        ListServerDisks::request(2)?.with(ListServerDisks::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    invalid(
        Access::Phoenix,
        ListOS::request()?.with(ListOS::PROJECT_ID, PROJECT)?,
        ContractError::Combination,
    );
    invalid(
        Access::Rpn,
        rpn::GetRpnStatus::request()?
            .with(rpn::GetRpnStatus::PROJECT_ID, PROJECT)?
            .with(rpn::GetRpnStatus::RPNV1_GROUP_ID, 42)?
            .with(rpn::GetRpnStatus::RPNV2_GROUP_ID, 42)?,
        ContractError::Combination,
    );
    invalid(
        Access::Vps,
        virtual_server::GetServer::request("42%2F..")?,
        ContractError::Value,
    );
    use virtual_server::ListServers as List;
    invalid(Access::Vps, List::request()?, ContractError::Combination);
    invalid(
        Access::Vps,
        List::request()?.with(List::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    invalid(
        Access::Vps,
        List::request()?
            .with(List::ORGANIZATION_ID, ORG)?
            .with(List::PROJECT_ID, PROJECT)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn rejects_malformed_hardware_scope_and_recovery_material_and_wipes_buffers() -> Result<()> {
    use api::*;
    for data in [
        server().replace(PROJECT, ORG),
        server().replace(ORG, PROJECT),
        server().replace("fr-par-1", "fr-par-2"),
        server().replace("42", "41"),
        String::from(r#"{"id":42}"#),
        String::from(r#"{"id":42,"id":"42"}"#),
    ] {
        refuses(
            Access::Phoenix,
            GetServer::request(42)?,
            &format!("{BASE}/servers/42"),
            &data,
        );
    }
    let devices = ["{}"; 129].join(",");
    let bad = format!(r#"{{"id":11,"name":"X","server_info":{{"disks":[{devices}]}}}}"#);
    refuses(
        Access::Phoenix,
        GetOffer::request(11)?.with(GetOffer::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/offers/11?project_id={PROJECT}"),
        &bad,
    );
    refuses(
        Access::Phoenix,
        GetRaid::request(42)?,
        &format!("{BASE}/servers/42/raid"),
        &format!(r#"{{"raid_arrays":[{{"raid_level":"raid1","disks":[{DISK},{DISK}]}}]}}"#),
    );
    refuses(
        Access::Phoenix,
        GetRescue::request(42)?,
        &format!("{BASE}/servers/42/rescue"),
        r#"{"os_id":3,"login":"fixture","password":"","protocol":"ssh"}"#,
    );
    refuses(
        Access::Phoenix,
        GetBMCAccess::request(42)?,
        &format!("{BASE}/servers/42/bmc-access"),
        r#"{"status":"created","login":"fixture","password":"fixture","expires_at":"2026-01-01T00:00:00Z","url":"https://name@host.invalid/"}"#,
    );
    refuses(
        Access::Phoenix,
        GetRemainingQuota::request()?.with(GetRemainingQuota::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/remaining-quota?project_id={PROJECT}"),
        r#"{"failover_ip_quota":1,"failover_ip_remaining_quota":2,"failover_block_quota":2,"failover_block_remaining_quota":1}"#,
    );
    refuses(
        Access::Phoenix,
        ListFailoverIPs::request()?
            .with(ListFailoverIPs::PROJECT_ID, PROJECT)?
            .with(ListFailoverIPs::ONLY_AVAILABLE, true)?,
        &format!("{BASE}/failover-ips?project_id={PROJECT}&only_available=true"),
        &list(
            "failover_ips",
            r#"{"id":"7","address":"192.0.2.3","server_id":"15"}"#,
        ),
    );
    Ok(())
}

#[test]
fn malformed_linked_documents_and_subnets_are_not_returned() -> Result<()> {
    for content in [
        r#"{"name":"../17.pdf","content_type":"application/pdf","content":"YQ=="}"#,
        r#"{"name":"file","content_type":"text/html","content":"YQ=="}"#,
        r#"{"name":"file","content_type":"application/pdf","content":"bad ??"}"#,
        r#"{"name":"file","content_type":"application/pdf","content":""}"#,
    ] {
        refuses(
            Access::Billing,
            bill::DownloadInvoice::request(17)?,
            "/dedibox/v1/invoices/17/download",
            content,
        );
    }
    refuses(
        Access::Billing,
        bill::GetInvoice::request(17)?,
        "/dedibox/v1/invoices/17",
        r#"{"id":17,"status":"paid","total_with_taxes":{"currency_code":"USD","units":"1","nanos":0},"total_without_taxes":{"currency_code":"EUR","units":1,"nanos":0}}"#,
    );
    refuses(
        Access::Billing,
        bill::GetRefund::request(17)?,
        "/dedibox/v1/refunds/17",
        r#"{"id":"18","status":"paid"}"#,
    );
    for block in [
        BLOCK.replace("db8:0:1", "db9:0:1"),
        BLOCK.replace("db8:0:1::", "db8:0:1::1"),
        BLOCK.replace("64", "129"),
        BLOCK.replace("2001:db8::", "192.0.2.1"),
    ] {
        refuses(
            Access::Ipv6,
            ipv6::GetIPv6Block::request()?.with(ipv6::GetIPv6Block::PROJECT_ID, PROJECT)?,
            &format!("/dedibox/v1/ipv6-block?project_id={PROJECT}"),
            &block,
        );
    }
    Ok(())
}

#[test]
fn group_members_and_virtual_servers_cannot_escape_their_selection() -> Result<()> {
    refuses(
        Access::RpnV1,
        v1::ListRpnGroupMembers::request(6)?.with(v1::ListRpnGroupMembers::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv1/groups/6/members?project_id={PROJECT}"),
        &list(
            "members",
            &format!(
                r#"{{"id":1,"group_id":7,"status":"active","server":{}}}"#,
                server()
            ),
        ),
    );
    for item in [
        format!(
            r#"{{"id":1,"status":"active","vlan":"3968","server":{}}}"#,
            server()
        ),
        format!(
            r#"{{"id":1,"status":"active","server":{}}}"#,
            server().replace(PROJECT, ORG)
        ),
    ] {
        refuses(
            Access::RpnV2,
            v2::ListRpnV2Members::request(8)?,
            "/dedibox/v1/rpnv2/groups/8/members",
            &list("members", &item),
        );
    }
    refuses(
        Access::San,
        san::ListIPs::request(70)?,
        "/dedibox/v1/rpn-sans/70/ips",
        &list(
            "ips",
            r#"{"server":{"id":42},"ip":{"address":"10.0.0.1"},"type":"rpnv2_subnet"}"#,
        ),
    );
    refuses(
        Access::Vps,
        virtual_server::GetServer::request("vps-42")?,
        "/vps/v1/servers/vps-42",
        &virtual_item().replace("vps-42", "42"),
    );
    refuses(
        Access::Vps,
        virtual_server::GetOffer::request(PROJECT)?,
        &format!("/vps/v1/offers/{PROJECT}"),
        &format!(
            r#"{{"id":"{PROJECT}","name":"wrong","srn":"srn://vps.scw.eu/servers/{PROJECT}"}}"#
        ),
    );
    Ok(())
}
