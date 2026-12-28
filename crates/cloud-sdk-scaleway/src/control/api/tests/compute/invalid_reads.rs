use super::*;
use ContractError::{
    Combination, Duplicate, Intent as NoIntent, Limit, Route, Scope, Value as Invalid,
};

#[test]
fn no_scope_inference_or_implicit_protected_read() -> Result<()> {
    let cx = case();
    let bare = Case {
        intent: Intent::default(),
        ..cx
    };
    bare.rejects(&v1::GetServer::request(ID)?, NoIntent);
    bare.rejects(&v1::ListServerUserData::request(ID)?, NoIntent);
    bare.rejects(&alpha::GetTemplate::request(ID)?, NoIntent);
    bare.rejects(&alpha::GetTemplateCloudInit::request(ID)?, NoIntent);
    bare.rejects(&alpha::GetUserData::request(ID, "key")?, NoIntent);
    cx.rejects(&v1::GetServer::request("bad")?, Invalid);
    cx.rejects(&v1::ListServers::request()?, Scope);
    cx.rejects(
        &v1::ListServers::request()?.with(v1::ListServers::ORGANIZATION, ORG)?,
        Scope,
    );
    cx.rejects(
        &v1::ListImages::request()?.with(v1::ListImages::PROJECT, OTHER)?,
        Scope,
    );
    cx.rejects(&volume::ListVolumes::request(OTHER)?, Scope);
    cx.rejects(&alpha::GetResourceCounts::request()?, Scope);
    cx.rejects(
        &alpha::GetResourceCounts::request()?
            .with(alpha::GetResourceCounts::ORGANIZATION_ID, ORG)?
            .with(alpha::GetResourceCounts::PROJECT_ID, PROJECT)?,
        Combination,
    );
    let unscoped = Case {
        account: AccountScope::Unscoped,
        ..cx
    };
    unscoped.rejects(&v1::GetVolume::request(ID)?, Scope);
    unscoped.rejects(&alpha::GetDedicatedPool::request(ID)?, Scope);
    unscoped.rejects(&alpha::GetUserData::request(ID, "x")?, Scope);
    unscoped.rejects(&v1::ListImages::request()?, Scope);
    let _ = unscoped.header_page(
        v1::ListImages::request()?.with(v1::ListImages::PUBLIC, true)?,
        &format!("{INSTANCE}/images?public=true"),
        &format!(r#"{{"images":[{{"id":"{ID}","public":true,"zone":"fr-par-1"}}]}}"#),
    )?;
    unscoped.rejects_body(
        &v1::GetImage::request(ID)?,
        &format!("{INSTANCE}/images/{ID}"),
        &format!(r#"{{"image":{{{},"public":false}}}}"#, owned()),
    );
    Ok(())
}

#[test]
fn version_and_user_data_aliases_are_closed() -> Result<()> {
    assert!(v1::GetServer::route(Locality::Global).is_err());
    let cx = case();
    let legacy = cx.client::<v1::GetServer>(&[]);
    let current = cx.client::<alpha::GetServer>(&[]);
    assert_eq!(
        legacy
            .prepare(&alpha::GetServer::request(ID)?, cx.intent)
            .err(),
        Some(Route)
    );
    assert_eq!(
        current
            .prepare(&v1::GetServer::request(ID)?, cx.intent)
            .err(),
        Some(Route)
    );
    cx.rejects(&alpha::GetUserData::request(ID, "cloud-init")?, Route);
    cx.rejects(&alpha::GetTemplateUserData::request(ID, "a/b")?, Invalid);
    cx.rejects(&alpha::GetUserData::request(ID, "%2e%2e")?, Invalid);
    let path = format!("{ALPHA}/servers/{ID}/user-data/key");
    let request = alpha::GetUserData::request(ID, "key")?;
    for data in [
        r#"{"key":"other","content":"YQ=="}"#,
        r#"{"key":"key","content":"YQ"}"#,
        r#"{"key":"key","content":null}"#,
        r#"{"key":"key","content":"AA==","content":"AQ=="}"#,
        r#"{"key":"key"}"#,
        r#"{"key":"key","content":[1]}"#,
        "not-json",
    ] {
        cx.rejects_body(&request, &path, data);
    }
    Ok(())
}

#[test]
fn filters_reject_invalid_addresses_widths_and_ambiguous_lists() -> Result<()> {
    let cx = case();
    let list = || v1::ListServers::request()?.with(v1::ListServers::PROJECT, PROJECT);
    cx.rejects(&list()?.with(v1::ListServers::PAGE, 0)?, Invalid);
    cx.rejects(&list()?.with(v1::ListServers::PER_PAGE, 101)?, Limit);
    cx.rejects(
        &list()?.with(v1::ListServers::PRIVATE_IP, "300.0.0.1")?,
        Invalid,
    );
    cx.rejects(
        &list()?.with(v1::ListServers::PRIVATE_NIC_MAC_ADDRESS, "01:02:ff")?,
        Invalid,
    );
    cx.rejects(
        &list()?.with(v1::ListServers::SERVERS, &[ID, ID])?,
        Duplicate,
    );
    cx.rejects(
        &list()?.with(v1::ListServers::SERVERS, &["not an ID"])?,
        Invalid,
    );
    cx.rejects(&list()?.with(v1::ListServers::TAGS, &["one,two"])?, Invalid);
    cx.rejects(
        &list()?
            .with(v1::ListServers::PRIVATE_NETWORK, ID)?
            .with(v1::ListServers::PRIVATE_NETWORKS, &[OTHER])?,
        Combination,
    );
    cx.rejects(
        &v1::ListIps::request()?
            .with(v1::ListIps::PROJECT, PROJECT)?
            .with(v1::ListIps::SERVER, ID)?
            .with(v1::ListIps::DETACHED, false)?,
        Combination,
    );
    cx.rejects(
        &alpha::ListServers::request(PROJECT)?.with(alpha::ListServers::PAGE_SIZE, 0)?,
        Limit,
    );
    cx.rejects(
        &alpha::ListServers::request(PROJECT)?.with(alpha::ListServers::PAGE_TOKEN, "")?,
        Invalid,
    );
    cx.rejects(
        &alpha::ListServers::request(PROJECT)?
            .with(alpha::ListServers::MAC_ADDRESSES, &["01:02:gg:04:05:06"])?,
        Invalid,
    );
    cx.rejects(
        &alpha::ListServers::request(PROJECT)?.with(alpha::ListServers::SERVER_IDS, &[ID; 513])?,
        Limit,
    );
    Ok(())
}

#[test]
fn response_identity_and_membership_must_match_the_reviewed_resource() -> Result<()> {
    let cx = case();
    let path = format!("{ALPHA}/servers/{ID}");
    let request = alpha::GetServer::request(ID)?;
    for item in [
        zonal().replace(ID, OTHER),
        zonal().replace(PROJECT, OTHER),
        zonal().replace("fr-par-1", "nl-ams-1"),
        format!(
            r#"{},"srn":"srn://instance.scw.eu/zones/fr-par-1/servers/{OTHER}""#,
            zonal()
        ),
        format!(
            r#"{},"srn":"srn://instance.scw.eu/zones/nl-ams-1/servers/{ID}""#,
            zonal()
        ),
        format!(
            r#"{},"srn":"srn://instance.scw.eu/zones/fr-par-1/volumes/{ID}""#,
            zonal()
        ),
        format!(
            r#"{},"public_network_interface":{{"ips":[{{"provisioned_address":"::1/129"}}]}}"#,
            zonal()
        ),
        format!(r#"{},"volumes":[{{"id":"not-uuid"}}]"#, zonal()),
        format!(
            r#"{},"windows_rdp_password":{{"encrypted_password":"test"}}"#,
            zonal()
        ),
        format!(r#""server":{{{}}}"#, owned()),
        format!(r#""project_id":"{PROJECT}","id":"{ID}""#),
    ] {
        cx.rejects_body(&request, &path, &format!("{{{item}}}"));
    }
    let path = format!("{INSTANCE}/servers/{ID}/private_nics/{OTHER}");
    cx.rejects_body(
        &v1::GetPrivateNIC::request(ID, OTHER)?,
        &path,
        &format!(r#"{{"private_nic":{{"server_id":"{OTHER}","id":"{OTHER}","zone":"fr-par-1"}}}}"#),
    );
    let path = format!("{INSTANCE}/servers/{ID}");
    let request = v1::GetServer::request(ID)?;
    for item in [
        owned().replace(ORG, OTHER),
        owned().replace(PROJECT, OTHER),
        format!(r#"{},"private_ip":"1.2.3.256""#, owned()),
        format!(
            r#"{},"volumes":{{"0":{{"id":"{OTHER}","server":{{"id":"{OTHER}"}}}}}}"#,
            owned()
        ),
        format!(
            r#"{},"public_ips":[{{"address":"::1","family":"inet"}}]"#,
            owned()
        ),
        format!(r#"{},"ipv6":{{"address":"192.0.2.1"}}"#, owned()),
        format!(r#"{},"admin_password_encrypted_value":"?""#, owned()),
    ] {
        cx.rejects_body(&request, &path, &format!(r#"{{"server":{{{item}}}}}"#));
    }
    Ok(())
}

#[test]
fn pages_never_use_cross_filter_entries_malformed_totals_or_stalled_cursors() -> Result<()> {
    let cx = case();
    let path =
        format!("{ALPHA}/servers?page_token=x&page_size=1&project_id={PROJECT}&server_ids={ID}");
    let request = alpha::ListServers::request(PROJECT)?
        .with(alpha::ListServers::PAGE_TOKEN, "x")?
        .with(alpha::ListServers::PAGE_SIZE, 1)?
        .with(alpha::ListServers::SERVER_IDS, &[ID])?;
    let item = format!("{{{}}}", zonal());
    for data in [
        format!(r#"{{"servers":[{item}],"next_page_token":"x","total_count":3}}"#),
        format!(r#"{{"servers":[{item},{item}],"total_count":3}}"#),
        format!(r#"{{"servers":[{item}],"total_count":0}}"#),
        format!(
            r#"{{"servers":[{}],"total_count":1}}"#,
            item.replace(ID, OTHER)
        ),
        String::from(r#"{"servers":[],"next_page_token":"more","total_count":1}"#),
        String::from(r#"{"servers":[],"total_count":-1}"#),
        String::from(r#"{"servers":[]}"#),
    ] {
        cx.rejects_body(&request, &path, &data);
    }
    for (total, body) in [
        (None, r#"{"volumes":{}}"#),
        (
            Some(b"1".as_slice()),
            r#"{"volumes":{"l_ssd":{"constraints":{"min":10,"max":9}}}}"#,
        ),
        (
            Some(b"0".as_slice()),
            r#"{"volumes":{"l_ssd":{"constraints":{"min":1,"max":9}}}}"#,
        ),
    ] {
        let _ = cx.compute_exchange(
            v1::ListVolumesTypes::request()?,
            Method::Get,
            &format!("{INSTANCE}/products/volumes"),
            None,
            Reply {
                status: StatusCode::OK,
                total,
                body,
                reject: true,
            },
        )?;
    }
    Ok(())
}

#[test]
fn malformed_sizes_ports_addresses_and_count_subsets_are_not_successes() -> Result<()> {
    let cx = case();
    for size in ["0", "-1", "18446744073709551616", "1.25", r#""0001""#] {
        cx.rejects_body(
            &volume::GetVolume::request(ID)?,
            &format!("{ALPHA}/volumes/{ID}"),
            &format!(r#"{{{},"size":{size}}}"#, zonal()),
        );
    }
    for ports in [r#"{"start":443,"end":80}"#, r#"{"start":1,"end":65536}"#] {
        cx.rejects_body(
            &alpha::GetSecurityGroup::request(ID)?,
            &format!("{ALPHA}/security-groups/{ID}"),
            &format!(r#"{{{},"rules":[{{"source_ports":{ports}}}]}}"#, zonal()),
        );
    }
    for ip in [
        r#""address":"192.0.2.2""#,
        r#""address":"192.0.2.1","prefix":"192.0.2.0/33""#,
        r#""address":"192.0.2.1","prefix":"198.51.100.0/24""#,
        r#""address":"192.0.2.1","type":"routed_ipv6""#,
    ] {
        cx.rejects_body(
            &v1::GetIp::request("192.0.2.1")?,
            &format!("{INSTANCE}/ips/192.0.2.1"),
            &format!(r#"{{"ip":{{{},{ip}}}}}"#, owned()),
        );
    }
    cx.rejects_body(
        &alpha::GetResourceCounts::request()?
            .with(alpha::GetResourceCounts::PROJECT_ID, PROJECT)?,
        &format!("{ALPHA}/resource-counts?project_id={PROJECT}"),
        r#"{"servers":1,"gpu_servers":2}"#,
    );
    Ok(())
}
