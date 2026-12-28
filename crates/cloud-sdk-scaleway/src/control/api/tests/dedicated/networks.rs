use super::ipv6::*;
use super::san::{AddIP, CreateRpnSan, DeleteRpnSan, RemoveIP};
use super::v1::*;
use super::v2::*;
use super::*;

#[test]
fn allocation_subnet_delegation_and_release() -> Result<()> {
    let path = "/dedibox/v1/ipv6-blocks/12";
    change!(
        Ipv6,
        CreateIPv6Block::request(PROJECT)?,
        Change::Order {
            remaining: 1,
            outstanding: 0
        },
        Post,
        "/dedibox/v1/ipv6-block",
        Some(&format!(r#"{{"project_id":"{PROJECT}"}}"#)),
        BLOCK,
    );
    let parent = Change::Subnet {
        id: 12,
        network: ok("2001:db8::".parse()),
        prefix: 48,
        remaining: 1,
    };
    change!(
        Ipv6,
        CreateIPv6BlockSubnet::request(12, "2001:db8:0:100::", 56)?,
        parent,
        Post,
        &format!("{path}/subnets"),
        Some(r#"{"address":"2001:db8:0:100::","cidr":56}"#),
        r#"{"id":13,"address":"2001:db8:0:100::","cidr":56}"#,
    );
    change!(
        Ipv6,
        CreateIPv6BlockSubnet::request(13, "2001:db8:0:101::", 64)?,
        Change::Subnet {
            id: 13,
            network: ok("2001:db8:0:100::".parse()),
            prefix: 56,
            remaining: 2
        },
        Post,
        "/dedibox/v1/ipv6-blocks/13/subnets",
        Some(r#"{"address":"2001:db8:0:101::","cidr":64}"#),
        r#"{"id":14,"address":"2001:db8:0:101::","cidr":64}"#,
    );
    change!(
        Ipv6,
        UpdateIPv6Block::request(12, &["ns1.example", "ns2.example"])?,
        Change::Delegate,
        Patch,
        path,
        Some(r#"{"nameservers":["ns1.example","ns2.example"]}"#),
        r#"{"id":12,"address":"2001:db8::","cidr":48,"nameservers":["ns2.example","ns1.example"]}"#,
    );
    change!(
        Ipv6,
        DeleteIPv6Block::request(14)?,
        Change::Terminate,
        Delete,
        "/dedibox/v1/ipv6-blocks/14",
        None,
        ""
    );
    Ok(())
}

#[test]
fn quota_and_delegation_evidence_must_match_the_customer_contract() -> Result<()> {
    for data in [
        r#"{"quotas":[{"cidr":48,"quota":"2"}],"total_count":1}"#,
        r#"{"quotas":[{"cidr":52,"quota":"1"}],"total_count":1}"#,
        r#"{"quotas":[{"cidr":56,"quota":"1"}],"total_count":2}"#,
    ] {
        let req = GetIPv6BlockQuotas::request()?.with(GetIPv6BlockQuotas::PROJECT_ID, PROJECT)?;
        let checked = review(Access::Ipv6, &req);
        case(Access::Ipv6, &checked).rejects_body(
            &req,
            &format!("/dedibox/v1/ipv6-block-quotas?project_id={PROJECT}"),
            data,
        );
    }
    let req = GetIPv6Block::request()?.with(GetIPv6Block::PROJECT_ID, PROJECT)?;
    let checked = review(Access::Ipv6, &req);
    case(Access::Ipv6, &checked).rejects_body(
        &req,
        &format!("/dedibox/v1/ipv6-block?project_id={PROJECT}"),
        r#"{"id":12,"address":"2001:db8::","cidr":48,"nameservers":["NS.example","ns.example."]}"#,
    );
    Ok(())
}

#[test]
fn delegation_clear_is_explicit_and_partial_assignments_are_rejected() -> Result<()> {
    for (servers, error) in [
        (&["ns1.example"][..], ContractError::Combination),
        (&["a", "b", "c", "d", "e", "f"][..], ContractError::Limit),
        (
            &["2001:db8::1", "2001:db8::01"][..],
            ContractError::Duplicate,
        ),
    ] {
        let request = UpdateIPv6Block::request(12, servers)?;
        let checked = review(Access::Ipv6, &request).change(Change::Delegate);
        case(Access::Ipv6, &checked).rejects(&request, error);
    }
    change!(
        Ipv6,
        UpdateIPv6Block::request(12, &[])?,
        Change::Delegate,
        Patch,
        "/dedibox/v1/ipv6-blocks/12",
        Some(r#"{"nameservers":[]}"#),
        r#"{"id":12,"address":"2001:db8::","cidr":48,"nameservers":[]}"#
    );
    Ok(())
}

#[test]
fn san_order_and_acl_changes_include_delete_body() -> Result<()> {
    let storage = read!(
        San,
        san::GetRpnSan::request(70)?,
        "/dedibox/v1/rpn-sans/70",
        &owned_item(70, r#""status":"active""#)
    );
    let ips = list(
        "ips",
        r#"{"server":{"id":42},"ip":{"ip_id":17,"address":"10.0.0.2"},"type":"server_ip"}"#,
    );
    let available = read!(
        San,
        san::ListAvailableIPs::request(70)?,
        "/dedibox/v1/rpn-sans/70/available-ips",
        &ips
    );
    let attached = read!(
        San,
        san::ListIPs::request(70)?,
        "/dedibox/v1/rpn-sans/70/ips",
        &ips
    );
    let grant = Change::GrantSan(&storage, &available);
    let bad = AddIP::request(70, &[18])?;
    let wrong = review(Access::San, &bad).change(grant);
    case(Access::San, &wrong).rejects(&bad, ContractError::Intent);
    let path = "/dedibox/v1/rpn-sans/70/ips";
    change!(
        San,
        CreateRpnSan::request(11, PROJECT)?,
        ORDER,
        Post,
        "/dedibox/v1/rpn-sans",
        Some(&format!(r#"{{"offer_id":11,"project_id":"{PROJECT}"}}"#)),
        SERVICE,
    );
    change!(
        San,
        AddIP::request(70, &[17])?,
        grant,
        Post,
        path,
        Some(r#"{"ip_ids":[17]}"#),
        "",
    );
    change!(
        San,
        RemoveIP::request(70, &[17])?,
        Change::RevokeSan(&storage, &attached),
        Delete,
        path,
        Some(r#"{"ip_ids":[17]}"#),
        "",
    );
    change!(
        San,
        DeleteRpnSan::request(70)?,
        Change::Terminate,
        Delete,
        "/dedibox/v1/rpn-sans/70",
        None,
        ""
    );
    Ok(())
}

#[test]
fn private_rpn_v1_membership_invitations_and_removals() -> Result<()> {
    let path = "/dedibox/v1/rpnv1/groups/6";
    let group = owned_item(6, r#""name":"first","active":true"#);
    let observed = invites()?;
    change!(
        RpnV1,
        CreateRpnGroup::request("first", &[42], &[], PROJECT)?,
        Change::Connect,
        Post,
        "/dedibox/v1/rpnv1/groups",
        Some(&format!(
            r#"{{"name":"first","server_ids":[42],"san_server_ids":[],"project_id":"{PROJECT}"}}"#
        )),
        &group,
    );
    change!(
        RpnV1,
        UpdateRpnGroupName::request(6, "first")?,
        Change::RenameGroup,
        Patch,
        path,
        Some(r#"{"name":"first"}"#),
        &group,
    );
    change!(
        RpnV1,
        AddRpnGroupMembers::request(6, &[], &[33])?,
        Change::Connect,
        Post,
        &format!("{path}/members"),
        Some(r#"{"server_ids":[],"san_server_ids":[33]}"#),
        &group,
    );
    change!(
        RpnV1,
        DeleteRpnGroupMembers::request(6, &[3])?,
        Change::Disconnect,
        Delete,
        &format!("{path}/members"),
        Some(r#"{"member_ids":[3]}"#),
        &group,
    );
    change!(
        RpnV1,
        RpnGroupInvite::request(6, &[23], PROJECT)?,
        Change::InviteExternal,
        Post,
        &format!("{path}/invite"),
        Some(&format!(
            r#"{{"server_ids":[23],"project_id":"{PROJECT}"}}"#
        )),
        "",
    );
    change!(
        RpnV1,
        AcceptRpnInvite::request(4)?,
        Change::AcceptInvite(&observed, 9),
        Post,
        "/dedibox/v1/rpnv1/invites/4/accept",
        None,
        "",
    );
    change!(
        RpnV1,
        RefuseRpnInvite::request(4)?,
        Change::RejectInvite(&observed, 9),
        Post,
        "/dedibox/v1/rpnv1/invites/4/refuse",
        None,
        "",
    );
    change!(
        RpnV1,
        LeaveRpnGroup::request(6, &[3])?,
        Change::Disconnect,
        Post,
        &format!("{path}/leave"),
        Some(r#"{"member_ids":[3]}"#),
        "",
    );
    change!(
        RpnV1,
        DeleteRpnGroup::request(6)?,
        Change::Terminate,
        Delete,
        path,
        None,
        ""
    );
    Ok(())
}

#[test]
fn rpn_v2_generation_bridge_vlan_and_members() -> Result<()> {
    let first = read!(
        RpnV1,
        GetRpnGroup::request(6)?,
        "/dedibox/v1/rpnv1/groups/6",
        &owned_item(6, r#""name":"first","active":true"#)
    );
    let second = read!(
        RpnV2,
        GetRpnV2Group::request(8)?,
        "/dedibox/v1/rpnv2/groups/8",
        &owned_item(
            8,
            r#""name":"second","status":"active","compatible_rpnv1":false"#
        )
    );
    let bridged = read!(
        RpnV2,
        GetRpnV2Group::request(8)?,
        "/dedibox/v1/rpnv2/groups/8",
        &owned_item(
            8,
            r#""name":"second","status":"active","compatible_rpnv1":true"#
        )
    );
    let members = read!(
        RpnV2,
        ListRpnV2Members::request(8)?,
        "/dedibox/v1/rpnv2/groups/8/members",
        &list(
            "members",
            &format!(
                r#"{{"id":3,"server":{},"status":"active","vlan":"37"}}"#,
                server()
            )
        )
    );
    let unknown = UpdateRpnV2VlanForMembers::request(8, &[4], 0)?;
    let checked = review(Access::RpnV2, &unknown).change(Change::Vlan(&second, &members));
    case(Access::RpnV2, &checked).rejects(&unknown, ContractError::Intent);
    let wrong = EnableRpnV2GroupCompatibility::request(8, 6)?;
    let checked = review(Access::RpnV2, &wrong).change(Change::Bridge(&bridged, &first));
    case(Access::RpnV2, &checked).rejects(&wrong, ContractError::Intent);
    let path = "/dedibox/v1/rpnv2/groups/8";
    let group = owned_item(8, r#""name":"second","type":"qinq","status":"active""#);
    change!(
        RpnV2,
        CreateRpnV2Group::request(PROJECT, "qinq", "second", &[42])?,
        Change::Connect,
        Post,
        "/dedibox/v1/rpnv2/groups",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","type":"qinq","name":"second","servers":[42]}}"#
        )),
        &group,
    );
    change!(
        RpnV2,
        UpdateRpnV2GroupName::request(8, "second")?,
        Change::RenameGroup,
        Patch,
        path,
        Some(r#"{"name":"second"}"#),
        &group,
    );
    change!(
        RpnV2,
        AddRpnV2Members::request(8, &[43])?,
        Change::Connect,
        Post,
        &format!("{path}/members"),
        Some(r#"{"servers":[43]}"#),
        "",
    );
    change!(
        RpnV2,
        UpdateRpnV2VlanForMembers::request(8, &[3], 0)?,
        Change::Vlan(&second, &members),
        Patch,
        &format!("{path}/vlan"),
        Some(r#"{"member_ids":[3],"vlan":0}"#),
        "",
    );
    change!(
        RpnV2,
        EnableRpnV2GroupCompatibility::request(8, 6)?,
        Change::Bridge(&second, &first),
        Post,
        &format!("{path}/enable-compatibility"),
        Some(r#"{"rpnv1_group_id":6}"#),
        "",
    );
    change!(
        RpnV2,
        DisableRpnV2GroupCompatibility::request(8)?,
        Change::Unbridge(&bridged),
        Post,
        &format!("{path}/disable-compatibility"),
        Some("{}"),
        "",
    );
    change!(
        RpnV2,
        DeleteRpnV2Members::request(8, &[3])?,
        Change::Disconnect,
        Delete,
        &format!("{path}/members"),
        Some(r#"{"member_ids":[3]}"#),
        "",
    );
    change!(
        RpnV2,
        DeleteRpnV2Group::request(8)?,
        Change::Terminate,
        Delete,
        path,
        None,
        ""
    );
    Ok(())
}
