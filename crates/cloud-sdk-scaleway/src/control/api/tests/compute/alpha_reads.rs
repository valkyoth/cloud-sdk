use super::*;
use alpha::*;

fn page<O: Operation>(
    request: Record<'_, O>,
    path: &str,
    field: &str,
    item: &str,
) -> ControlResponse<O> {
    let list = format!(r#"{{"{field}":[{item}],"next_page_token":null,"total_count":"1"}}"#);
    let response = case().exchange(
        request,
        Method::Get,
        &format!("{ALPHA}/{path}"),
        None,
        &list,
    );
    assert_eq!(response.page().and_then(Page::total), Some(1));
    assert_eq!(response.page().map(Page::count), Some(1));
    response
}

#[test]
fn dedicated_pool_and_capacity_use_organization_or_project() -> Result<()> {
    let cx = case();
    let pool = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","zone":"fr-par-1","srn":"srn://instance.scw.eu/zones/fr-par-1/dedicated-pools/{ID}"}}"#
    );
    let _ = page(
        ListDedicatedPools::request(ORG)?,
        &format!("dedicated-pools?organization_id={ORG}"),
        "dedicated_pools",
        &pool,
    );
    let _ = cx.exchange(
        GetDedicatedPool::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/dedicated-pools/{ID}"),
        None,
        &pool,
    );
    let typ =
        r#"{"name":"DEV1-S","vcpu_count":2,"memory":"2147483648","availability":"available"}"#;
    let _ = page(
        ListDedicatedPoolServerTypes::request(ID)?,
        &format!("dedicated-pools/{ID}/server-types"),
        "server_types",
        typ,
    );
    let _ = page(
        ListServerTypes::request()?,
        "server-types",
        "server_types",
        typ,
    );
    let _ = page(
        ListServerCompatibleTypes::request(ID)?,
        &format!("servers/{ID}/compatible-types"),
        "server_types",
        typ,
    );
    let _ = cx.exchange(
        GetResourceCounts::request()?.with(GetResourceCounts::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{ALPHA}/resource-counts?project_id={PROJECT}"),
        None,
        r#"{"servers":4,"gpu_servers":1,"servers_by_type":{"DEV1-S":3}}"#,
    );
    Ok(())
}

#[test]
fn project_scoped_servers_bind_repeated_filters_and_preserve_opaque_cursors() -> Result<()> {
    let cx = case();
    let server = format!(
        r#"{{{},"status":"started","tags":["one","a+b"],"placement_group_id":null,"srn":"srn://instance.scw.eu/zones/fr-par-1/servers/{ID}"}}"#,
        zonal()
    );
    let list = ListServers::request(PROJECT)?
        .with(ListServers::TAGS, &["one", "a+b"])?
        .with(ListServers::SERVER_IDS, &[ID, OTHER])?
        .with(ListServers::PAGE_SIZE, 2)?
        .with(ListServers::PAGE_TOKEN, "x&=")?;
    let result = cx.exchange(list,Method::Get,
        &format!("{ALPHA}/servers?page_token=x%26%3D&page_size=2&project_id={PROJECT}&server_ids={ID}&server_ids={OTHER}&tags=one&tags=a%2Bb"),
        None,&format!(r#"{{"servers":[{server}],"next_page_token":"next","total_count":3}}"#));
    assert!(
        result
            .data()?
            .get(ListServersResponse::NEXT_PAGE_TOKEN)?
            .required()?
            .inspect(|s| s == "next")?
    );
    let _ = cx.exchange(
        GetServer::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/servers/{ID}"),
        None,
        &server,
    );
    let base = format!("{{{}}}", zonal());
    let _ = page(
        ListPlacementGroups::request(PROJECT)?,
        &format!("placement-groups?project_id={PROJECT}"),
        "placement_groups",
        &base,
    );
    let _ = cx.exchange(
        GetPlacementGroup::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/placement-groups/{ID}"),
        None,
        &base,
    );
    Ok(())
}

#[test]
fn unknown_server_status_is_preserved_in_list_and_detail() -> Result<()> {
    let server = format!(r#"{{{},"status":"future_server_state"}}"#, zonal());
    let list = case().exchange(
        ListServers::request(PROJECT)?,
        Method::Get,
        &format!("{ALPHA}/servers?project_id={PROJECT}"),
        None,
        &format!(r#"{{"servers":[{server}],"total_count":1}}"#),
    );
    let summaries = list.data()?.get(ListServersResponse::SERVERS)?.required()?;
    let summary = summaries.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        summary
            .get(ServerSummary::STATUS)?
            .required()?
            .inspect(|s| s == "future_server_state")?
    );
    let detail = case().exchange(
        GetServer::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/servers/{ID}"),
        None,
        &server,
    );
    assert!(
        detail
            .data()?
            .get(Server::STATUS)?
            .required()?
            .inspect(|s| s == "future_server_state")?
    );
    Ok(())
}

#[test]
fn alpha_network_interfaces_and_security_groups_have_distinct_envelopes() -> Result<()> {
    let cx = case();
    let nic = format!(
        r#"{{{},"server_id":"{OTHER}","mac_address":"02:00:00:03:00:07"}}"#,
        zonal()
    );
    let _ = page(
        ListPrivateNetworkInterfaces::request(PROJECT)?
            .with(ListPrivateNetworkInterfaces::SERVER_IDS, &[OTHER])?,
        &format!("private-network-interfaces?project_id={PROJECT}&server_ids={OTHER}"),
        "private_network_interfaces",
        &nic,
    );
    let _ = cx.exchange(
        GetPrivateNetworkInterface::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/private-network-interfaces/{ID}"),
        None,
        &nic,
    );
    let _ = page(
        ListSecurityGroups::request(PROJECT)?,
        &format!("security-groups?project_id={PROJECT}"),
        "security_groups",
        &format!("{{{}}}", zonal()),
    );
    let rules = r#"[{"protocol":"tcp","source_ip_range":"2001:db8::/32","destination_ports":{"start":443,"end":443}}]"#;
    let _ = cx.exchange(
        GetSecurityGroup::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/security-groups/{ID}"),
        None,
        &format!(r#"{{{},"rules":{rules}}}"#, zonal()),
    );
    Ok(())
}

#[test]
fn user_data_and_cloud_init_are_protected_json_in_alpha() -> Result<()> {
    let cx = case();
    let _ = page(
        ListTemplates::request(PROJECT)?,
        &format!("templates?project_id={PROJECT}"),
        "templates",
        &format!("{{{}}}", zonal()),
    );
    let _ = cx.exchange(
        GetTemplate::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/templates/{ID}"),
        None,
        &format!("{{{}}}", zonal()),
    );
    let _ = cx.exchange(
        CheckTemplate::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/templates/{ID}/check"),
        None,
        "",
    );
    let server = format!("servers/{ID}/user-data");
    let template = format!("templates/{ID}/user-data");
    let _ = page(
        ListUserDataKeys::request(ID)?,
        &server,
        "keys",
        r#""custom""#,
    );
    let _ = page(
        ListTemplateUserDataKeys::request(ID)?,
        &template,
        "keys",
        r#""custom""#,
    );
    let init = r#"{"key":"cloud-init","content":"AAEC/w=="}"#;
    let custom = r#"{"key":"custom","content":"YQ=="}"#;
    let result = cx.exchange(
        GetServerCloudInit::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/{server}/cloud-init"),
        None,
        init,
    );
    let protected = result.data()?.get(UserData::CONTENT)?.required()?;
    assert_eq!(format!("{protected:?}"), "Observed([redacted])");
    assert!(protected.inspect(|s| s == "AAEC/w==")?);
    let _ = cx.exchange(
        GetTemplateCloudInit::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/{template}/cloud-init"),
        None,
        init,
    );
    let _ = cx.exchange(
        GetUserData::request(ID, "custom")?,
        Method::Get,
        &format!("{ALPHA}/{server}/custom"),
        None,
        custom,
    );
    let _ = cx.exchange(
        GetTemplateUserData::request(ID, "custom")?,
        Method::Get,
        &format!("{ALPHA}/{template}/custom"),
        None,
        custom,
    );
    Ok(())
}

#[test]
fn alpha_volume_interface_does_not_use_v1_maps_or_wrappers() -> Result<()> {
    let disk = format!(
        r#"{{{},"size":"20000000000","volume_type":"l_ssd"}}"#,
        zonal()
    );
    let snapshot = format!(
        r#"{{{},"size":20000000000,"base_volume_id":"{OTHER}"}}"#,
        zonal()
    );
    let _ = page(
        volume::ListVolumeTypes::request()?,
        "volume-types",
        "volume_types",
        r#"{"name":"l_ssd","min_size":"1000000000","max_size":"1000000000000"}"#,
    );
    let _ = page(
        volume::ListVolumes::request(PROJECT)?,
        &format!("volumes?project_id={PROJECT}"),
        "volumes",
        &disk,
    );
    let _ = case().exchange(
        volume::GetVolume::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/volumes/{ID}"),
        None,
        &disk,
    );
    let _ = page(
        volume::ListSnapshots::request(PROJECT)?
            .with(volume::ListSnapshots::BASE_VOLUME_ID, OTHER)?,
        &format!("snapshots?project_id={PROJECT}&base_volume_id={OTHER}"),
        "snapshots",
        &snapshot,
    );
    let _ = case().exchange(
        volume::GetSnapshot::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/snapshots/{ID}"),
        None,
        &snapshot,
    );
    Ok(())
}
