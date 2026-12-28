use super::*;
use ComputeEffect::*;
use v1::*;

#[test]
fn reserve_change_release_and_delete_have_different_wire_effects() -> Result<()> {
    let path = format!("{INSTANCE}/ips");
    let ip = format!(
        r#"{{"ip":{{{},"type":"routed_ipv4","address":"192.0.2.1","prefix":"192.0.2.1/32"}}}}"#,
        owned()
    );
    write(&review::<CreateIp>(&[])).created(
        CreateIp::request("routed_ipv4")?.with(CreateIp::PROJECT, PROJECT)?,
        &path,
        &format!(r#"{{"project":"{PROJECT}","type":"routed_ipv4"}}"#),
        &ip,
    )?;
    let _ = write(&review::<UpdateIp>(&["192.0.2.1"]).effects(&[Replace])).exchange(
        UpdateIp::request("192.0.2.1")?.with_null(UpdateIp::REVERSE)?,
        Method::Patch,
        &format!("{path}/192.0.2.1"),
        Some(r#"{"reverse":null}"#),
        &ip,
    );
    let _ = write(&review::<ReleaseIpToIpam>(&[ID]).attachment(ID, None)).exchange(
        ReleaseIpToIpam::request(ID)?,
        Method::Post,
        &format!("{path}/{ID}/release-to-ipam"),
        Some("{}"),
        "",
    );
    let _ = write(&review::<DeleteIp>(&[ID]).attachment(ID, None)).exchange(
        DeleteIp::request(ID)?,
        Method::Delete,
        &format!("{path}/{ID}"),
        None,
        "",
    );
    write(&review::<DeleteIp>(&[ID]).attachment(ID, Some(OTHER)))
        .rejects(&DeleteIp::request(ID)?, ContractError::Intent);
    write(&review::<UpdateIp>(&[ID])).rejects(
        &UpdateIp::request(ID)?.with(UpdateIp::REVERSE, "https://wrong.invalid")?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn private_nic_checked_parent_and_direct_patch_response() -> Result<()> {
    let path = format!("{INSTANCE}/servers/{ID}/private_nics");
    let nic = format!(
        r#"{{"server_id":"{ID}","id":"{OTHER}","zone":"fr-par-1","private_network_id":"{PROJECT}"}}"#
    );
    write(&review::<CreatePrivateNIC>(&[ID])).created(
        CreatePrivateNIC::request(ID, PROJECT)?.with(CreatePrivateNIC::IPAM_IP_IDS, &[ORG])?,
        &path,
        &format!(r#"{{"private_network_id":"{PROJECT}","ipam_ip_ids":["{ORG}"]}}"#),
        &format!(r#"{{"private_nic":{nic}}}"#),
    )?;
    let _ = write(&review::<UpdatePrivateNIC>(&[ID, OTHER])).exchange(
        UpdatePrivateNIC::request(ID, OTHER)?.with(UpdatePrivateNIC::TAGS, &["private"])?,
        Method::Patch,
        &format!("{path}/{OTHER}"),
        Some(r#"{"tags":["private"]}"#),
        &nic,
    );
    let _ = write(&review::<DeletePrivateNIC>(&[ID, OTHER]).attachment(OTHER, Some(ID))).exchange(
        DeletePrivateNIC::request(ID, OTHER)?,
        Method::Delete,
        &format!("{path}/{OTHER}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn placement_replacements_require_exact_membership_not_just_success_status() -> Result<()> {
    let path = format!("{INSTANCE}/placement_groups");
    let group = format!(r#"{{"placement_group":{{{}}}}}"#, owned());
    write(&review::<CreatePlacementGroup>(&[])).created(
        CreatePlacementGroup::request("spread")?.with(CreatePlacementGroup::PROJECT, PROJECT)?,
        &path,
        &format!(r#"{{"name":"spread","project":"{PROJECT}"}}"#),
        &group,
    )?;
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdatePlacementGroup>(&[ID])).exchange(
        UpdatePlacementGroup::request(ID)?.with(UpdatePlacementGroup::NAME, "new")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"new"}"#),
        &group,
    );
    let _ = write(&review::<SetPlacementGroup>(&[ID]).effects(&[Replace])).exchange(
        SetPlacementGroup::request(ID, "spread", "enforced", "max_availability")?,
        Method::Put,
        &path,
        Some(r#"{"name":"spread","policy_mode":"enforced","policy_type":"max_availability"}"#),
        &group,
    );
    let members = format!("{path}/servers");
    let body = format!(r#"{{"servers":["{OTHER}"]}}"#);
    let result = format!(r#"{{"servers":[{{"id":"{OTHER}","policy_respected":true}}]}}"#);
    let _ = write(&review::<SetPlacementGroupServers>(&[ID]).effects(&[Replace])).exchange(
        SetPlacementGroupServers::request(ID, &[OTHER])?,
        Method::Put,
        &members,
        Some(&body),
        &result,
    );
    let update = review::<UpdatePlacementGroupServers>(&[ID]).effects(&[Replace]);
    let _ = write(&update).exchange(
        UpdatePlacementGroupServers::request(ID, &[OTHER])?,
        Method::Patch,
        &members,
        Some(&body),
        &result,
    );
    write(&update).malformed(
        UpdatePlacementGroupServers::request(ID, &[OTHER])?,
        Method::Patch,
        &members,
        &body,
        r#"{"servers":[]}"#,
    )?;
    let _ = write(&review::<DeletePlacementGroup>(&[ID])).exchange(
        DeletePlacementGroup::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
