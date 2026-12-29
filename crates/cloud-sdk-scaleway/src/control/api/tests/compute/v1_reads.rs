use super::*;
use v1::*;

#[test]
fn server_views_filter_by_project_and_keep_secret_values_borrowed() -> Result<()> {
    let cx = case();
    let item = format!(
        r#"{{{},"state":"future","private_ip":null,"admin_password_encrypted_value":"AQI=","unknown":true}}"#,
        owned()
    );
    let list = ListServers::request()?
        .with(ListServers::PROJECT, PROJECT)?
        .with(ListServers::TAGS, &["my tag", "env&prod"])?
        .with(ListServers::PRIVATE_NETWORKS, &[OTHER])?
        .with(ListServers::SERVERS, &[ID, OTHER])?
        .with(ListServers::PAGE, 1)?
        .with(ListServers::PER_PAGE, 2)?;
    let _ = cx.header_page(list,&format!("{INSTANCE}/servers?per_page=2&page=1&project={PROJECT}&tags=my%20tag%2Cenv%26prod&private_networks={OTHER}&servers={ID}%2C{OTHER}"),
        &format!(r#"{{"servers":[{item}]}}"#))?;
    let path = format!("{INSTANCE}/servers/{ID}");
    let result = cx.exchange(
        GetServer::request(ID)?,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"server":{item}}}"#),
    );
    let server = result.data()?.get(GetServerResponse::SERVER)?.required()?;
    assert!(matches!(server.get(Server::PRIVATE_IP)?, Presence::Null));
    assert!(matches!(server.get(Server::DNS)?, Presence::Absent));
    assert!(
        server
            .get(Server::STATE)?
            .required()?
            .inspect(|v| v == "future")?
    );
    let encrypted = server
        .get(Server::ADMIN_PASSWORD_ENCRYPTED_VALUE)?
        .required()?;
    assert_eq!(format!("{encrypted:?}"), "Observed([redacted])");
    let _ = cx.exchange(
        ListServerActions::request(ID)?,
        Method::Get,
        &format!("{path}/action"),
        None,
        r#"{"actions":["poweron","future"]}"#,
    );
    let _ = cx.exchange(
        GetServerCompatibleTypes::request(ID)?,
        Method::Get,
        &format!("{path}/compatible-types"),
        None,
        r#"{"compatible_types":["DEV1-S"]}"#,
    );
    let _ = cx.exchange(
        ListServerUserData::request(ID)?,
        Method::Get,
        &format!("{path}/user_data"),
        None,
        r#"{"user_data":["cloud-init","boot"]}"#,
    );
    Ok(())
}

#[test]
fn catalogs_use_header_counts_even_for_dynamic_maps() -> Result<()> {
    let cx = case();
    let _ = cx.exchange(GetDashboard::request()?.with(GetDashboard::PROJECT,PROJECT)?,Method::Get,
        &format!("{INSTANCE}/dashboard?project={PROJECT}"),None,
        r#"{"dashboard":{"servers_count":3,"running_servers_count":1,"servers_by_types":{"DEV1-S":3}}}"#);
    let path = format!("{INSTANCE}/products");
    let types = cx.header_page(
        ListServersTypes::request()?.with(ListServersTypes::PAGE, 1)?,
        &format!("{path}/servers?page=1"),
        r#"{"servers":{"DEV1-S":{"ncpus":2,"ram":"2147483648","gpu":null,"hourly_price":0.012}}}"#,
    )?;
    let availability = cx.header_page(
        GetServerTypesAvailability::request()?,
        &format!("{path}/servers/availability"),
        r#"{"servers":{"DEV1-S":{"availability":"available"}}}"#,
    )?;
    let by_name = availability
        .data()?
        .get(GetServerTypesAvailabilityResponse::SERVERS)?
        .required()?;
    assert!(matches!(by_name.get("dev1-s")?, Presence::Absent));
    types
        .data()?
        .get(ListServersTypesResponse::SERVERS)?
        .required()?
        .visit(|label, typ| {
            assert_eq!(label, "DEV1-S");
            assert_eq!(typ.get(ServerType::NCPUS)?.required()?, 2);
            let stock = by_name.get(label)?.required()?;
            assert!(
                stock
                    .get(GetServerTypesAvailabilityResponseAvailability::AVAILABILITY)?
                    .required()?
                    .inspect(|value| value == "available")?
            );
            Ok(())
        })?;
    let _ = cx.header_page(
        ListVolumesTypes::request()?,
        &format!("{path}/volumes"),
        r#"{"volumes":{"l_ssd":{"constraints":{"min":1000000000,"max":"50000000000"}}}}"#,
    )?;
    Ok(())
}

#[test]
fn placement_and_security_paths_are_not_alpha_aliases() -> Result<()> {
    let cx = case();
    let group = format!("{{{}}}", owned());
    let path = format!("{INSTANCE}/placement_groups");
    let _ = cx.header_page(
        ListPlacementGroups::request()?
            .with(ListPlacementGroups::PROJECT, PROJECT)?
            .with(ListPlacementGroups::TAGS, &["a", "b"])?,
        &format!("{path}?project={PROJECT}&tags=a%2Cb"),
        &format!(r#"{{"placement_groups":[{group}]}}"#),
    )?;
    let _ = cx.exchange(
        GetPlacementGroup::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}"),
        None,
        &format!(r#"{{"placement_group":{group}}}"#),
    );
    let _ = cx.exchange(
        GetPlacementGroupServers::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}/servers"),
        None,
        &format!(r#"{{"servers":[{{"id":"{OTHER}","policy_respected":true}}]}}"#),
    );
    let path = format!("{INSTANCE}/security_groups");
    let _ = cx.header_page(
        ListSecurityGroups::request()?
            .with(ListSecurityGroups::PROJECT, PROJECT)?
            .with(ListSecurityGroups::TAGS, &["a", "b"])?,
        &format!("{path}?project={PROJECT}&tags=a%2Cb"),
        &format!(r#"{{"security_groups":[{group}]}}"#),
    )?;
    let _ = cx.exchange(
        GetSecurityGroup::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}"),
        None,
        &format!(r#"{{"security_group":{group}}}"#),
    );
    let rule = format!(
        r#"{{"id":"{OTHER}","zone":"fr-par-1","protocol":"TCP","ip_range":"192.0.2.0/24","dest_port_from":443,"dest_port_to":null}}"#
    );
    let rules = format!(r#"{{"rules":[{rule}]}}"#);
    let _ = cx.exchange(
        ListDefaultSecurityGroupRules::request()?,
        Method::Get,
        &format!("{path}/default/rules"),
        None,
        &rules,
    );
    let _ = cx.header_page(
        ListSecurityGroupRules::request(ID)?,
        &format!("{path}/{ID}/rules"),
        &rules,
    )?;
    let _ = cx.exchange(
        GetSecurityGroupRule::request(ID, OTHER)?,
        Method::Get,
        &format!("{path}/{ID}/rules/{OTHER}"),
        None,
        &format!(r#"{{"rule":{rule}}}"#),
    );
    Ok(())
}

#[test]
fn ips_accept_address_or_id_and_nic_pages_use_body_totals() -> Result<()> {
    let cx = case();
    let item = format!(
        r#"{{{},"address":"2001:db8::1","prefix":"2001:db8::/64","type":"routed_ipv6","reverse":null}}"#,
        owned()
    );
    let path = format!("{INSTANCE}/ips");
    let _ = cx.header_page(
        ListIps::request()?
            .with(ListIps::PROJECT, PROJECT)?
            .with(ListIps::TAGS, &["one", "two"])?
            .with(ListIps::TYPE_, "routed_ipv6")?
            .with(ListIps::DETACHED, true)?,
        &format!("{path}?project={PROJECT}&tags=one%2Ctwo&type=routed_ipv6&detached=true"),
        &format!(r#"{{"ips":[{item}]}}"#),
    )?;
    for (selector, wire) in [(ID, ID), ("2001:db8::1", "2001%3Adb8%3A%3A1")] {
        let _ = cx.exchange(
            GetIp::request(selector)?,
            Method::Get,
            &format!("{path}/{wire}"),
            None,
            &format!(r#"{{"ip":{item}}}"#),
        );
    }
    let path = format!("{INSTANCE}/servers/{ID}/private_nics");
    let nic = format!(
        r#"{{"id":"{OTHER}","server_id":"{ID}","mac_address":"02:00:00:00:01:ab","zone":"fr-par-1"}}"#
    );
    let response = cx.exchange(
        ListPrivateNICs::request(ID)?.with(ListPrivateNICs::TAGS, &["one", "two"])?,
        Method::Get,
        &format!("{path}?tags=one%2Ctwo"),
        None,
        &format!(r#"{{"private_nics":[{nic}],"total_count":"1"}}"#),
    );
    assert_eq!(response.page().and_then(Page::total), Some(1));
    let _ = cx.exchange(
        GetPrivateNIC::request(ID, OTHER)?,
        Method::Get,
        &format!("{path}/{OTHER}"),
        None,
        &format!(r#"{{"private_nic":{nic}}}"#),
    );
    Ok(())
}

#[test]
fn image_volume_snapshot_preserve_legacy_tag_dialects() -> Result<()> {
    let cx = case();
    let image = format!(r#"{{{},"public":false,"arch":"x86_64"}}"#, owned());
    let path = format!("{INSTANCE}/images");
    let _ = cx.header_page(
        ListImages::request()?
            .with(ListImages::PROJECT, PROJECT)?
            .with(ListImages::TAGS, "os")?,
        &format!("{path}?project={PROJECT}&tags=os"),
        &format!(r#"{{"images":[{image}]}}"#),
    )?;
    let _ = cx.exchange(
        GetImage::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}"),
        None,
        &format!(r#"{{"image":{image}}}"#),
    );
    let disk = format!(
        r#"{{{},"size":"10000000000","volume_type":"l_ssd"}}"#,
        owned()
    );
    let path = format!("{INSTANCE}/volumes");
    let _ = cx.header_page(
        ListVolumes::request()?
            .with(ListVolumes::PROJECT, PROJECT)?
            .with(ListVolumes::TAGS, &["a", "b"])?,
        &format!("{path}?project={PROJECT}&tags=a%2Cb"),
        &format!(r#"{{"volumes":[{disk}]}}"#),
    )?;
    let _ = cx.exchange(
        GetVolume::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}"),
        None,
        &format!(r#"{{"volume":{disk}}}"#),
    );
    let path = format!("{INSTANCE}/snapshots");
    let _ = cx.header_page(
        ListSnapshots::request()?
            .with(ListSnapshots::PROJECT, PROJECT)?
            .with(ListSnapshots::TAGS, "base")?,
        &format!("{path}?project={PROJECT}&tags=base"),
        &format!(r#"{{"snapshots":[{disk}]}}"#),
    )?;
    let _ = cx.exchange(
        GetSnapshot::request(ID)?,
        Method::Get,
        &format!("{path}/{ID}"),
        None,
        &format!(r#"{{"snapshot":{disk}}}"#),
    );
    Ok(())
}
