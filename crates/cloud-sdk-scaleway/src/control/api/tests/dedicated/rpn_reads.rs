use super::rpn::*;
use super::san::{GetRpnSan, ListAvailableIPs, ListIPs, ListRpnSans};
use super::v1::*;
use super::v2::*;
use super::*;

#[test]
fn rpn_capability_and_san_acl_types() -> Result<()> {
    let _ = read!(
        Rpn,
        GetRpnStatus::request()?
            .with(GetRpnStatus::PROJECT_ID, PROJECT)?
            .with(GetRpnStatus::RPNV2_GROUP_ID, 8)?,
        &format!("/dedibox/v1/rpn/status?project_id={PROJECT}&rpnv2_group_id=8"),
        r#"{"status":"operational","operations_left":0}"#,
    );
    let _ = read!(
        Rpn,
        ListRpnServerCapabilities::request()?
            .with(ListRpnServerCapabilities::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpn/server-capabilities?project_id={PROJECT}"),
        &list(
            "servers",
            r#"{"id":"42","zone":"fr-par-1","rpn_version":2}"#
        ),
    );
    let storage = owned_item(70, r#""status":"active","storage_size":"8192""#);
    let _ = read!(
        San,
        ListRpnSans::request()?.with(ListRpnSans::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpn-sans?project_id={PROJECT}"),
        &list("rpn_sans", &storage),
    );
    let _ = read!(
        San,
        GetRpnSan::request(70)?,
        "/dedibox/v1/rpn-sans/70",
        &storage
    );
    let _ = read!(
        San,
        ListAvailableIPs::request(70)?.with(ListAvailableIPs::TYPE_, "server_ip")?,
        "/dedibox/v1/rpn-sans/70/available-ips?type=server_ip",
        &list(
            "ips",
            r#"{"server":{"id":42},"ip":{"address":"10.1.0.5","cidr":32},"type":"server_ip"}"#
        ),
    );
    let _ = read!(
        San,
        ListIPs::request(70)?.with(ListIPs::TYPE_, "rpnv2_subnet")?,
        "/dedibox/v1/rpn-sans/70/ips?type=rpnv2_subnet",
        &list(
            "ips",
            r#"{"rpnv2_group":{"id":8},"ip":{"address":"10.1.0.0","cidr":24},"type":"rpnv2_subnet"}"#
        ),
    );
    Ok(())
}

#[test]
fn v1_members_and_invitations_use_separate_ids() -> Result<()> {
    let group = owned_item(6, r#""name":"first","active":true"#);
    let _ = read!(
        RpnV1,
        ListRpnCapableSanServers::request()?.with(ListRpnCapableSanServers::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv1/capable-san-servers?project_id={PROJECT}"),
        &list("san_servers", r#"{"id":33,"zone":"fr-par-1","sans":[]}"#),
    );
    let _ = read!(
        RpnV1,
        ListRpnCapableServers::request()?.with(ListRpnCapableServers::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv1/capable-servers?project_id={PROJECT}"),
        &list("servers", &server()),
    );
    let _ = read!(
        RpnV1,
        ListRpnGroups::request()?.with(ListRpnGroups::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv1/groups?project_id={PROJECT}"),
        &list("rpn_groups", &group),
    );
    let _ = read!(
        RpnV1,
        GetRpnGroup::request(6)?,
        "/dedibox/v1/rpnv1/groups/6",
        &group
    );
    let _ = read!(
        RpnV1,
        ListRpnGroupMembers::request(6)?.with(ListRpnGroupMembers::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv1/groups/6/members?project_id={PROJECT}"),
        &list(
            "members",
            &format!(
                r#"{{"id":3,"group_id":6,"server":{},"status":"active"}}"#,
                server()
            )
        ),
    );
    let _ = read!(
        RpnV1,
        ListRpnInvites::request(PROJECT)?,
        &format!("/dedibox/v1/rpnv1/invites?project_id={PROJECT}"),
        &list(
            "members",
            r#"{"id":"4","group_id":"9","status":"pending_invitation"}"#
        ),
    );
    Ok(())
}

#[test]
fn v2_groups_members_logs_and_compatibility() -> Result<()> {
    let group = owned_item(
        8,
        r#""name":"second","status":"active","subnet":{"address":"10.1.0.0","cidr":24},"gateway":"10.1.0.1""#,
    );
    let _ = read!(
        RpnV2,
        ListRpnV2Groups::request()?.with(ListRpnV2Groups::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv2/groups?project_id={PROJECT}"),
        &list("rpn_groups", &group),
    );
    let _ = read!(
        RpnV2,
        GetRpnV2Group::request(8)?,
        "/dedibox/v1/rpnv2/groups/8",
        &group
    );
    let _ = read!(
        RpnV2,
        ListRpnV2CapableResources::request()?
            .with(ListRpnV2CapableResources::PROJECT_ID, PROJECT)?,
        &format!("/dedibox/v1/rpnv2/groups/capable?project_id={PROJECT}"),
        &list("servers", &server()),
    );
    let _ = read!(
        RpnV2,
        ListRpnV2Members::request(8)?.with(ListRpnV2Members::TYPE_, "server")?,
        "/dedibox/v1/rpnv2/groups/8/members?type=server",
        &list(
            "members",
            &format!(
                r#"{{"id":3,"server":{},"vlan":"3967","status":"active"}}"#,
                server()
            )
        ),
    );
    let _ = read!(
        RpnV2,
        ListRpnV2GroupLogs::request(8)?,
        "/dedibox/v1/rpnv2/groups/8/logs",
        &list(
            "logs",
            &format!(r#"{{"id":4,"group":{group},"action":"group_created","status":"success"}}"#)
        ),
    );
    Ok(())
}
