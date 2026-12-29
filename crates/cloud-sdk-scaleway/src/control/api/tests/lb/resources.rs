use super::*;

fn offer(kind: &str) -> String {
    lb().replace(r#""status""#, &format!(r#""type":"{kind}","status""#))
}

#[test]
fn provision_replace_migrate_and_delete() -> Result<()> {
    write(
        LbChange::Provision,
        || {
            CreateLb::request("edge", false, "LB-S")?
                .with(CreateLb::PROJECT_ID, PROJECT)?
                .with(CreateLb::TAGS, &["live"])?
                .with(CreateLb::ASSIGN_FLEXIBLE_IPV6, false)
        },
        Method::Post,
        "lbs",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"edge","assign_flexible_ip":false,"assign_flexible_ipv6":false,"tags":["live"],"type":"LB-S"}}"#
        )),
        &offer("LB-S"),
    )?;
    write(
        LbChange::Replace,
        || UpdateLb::request(LB, "edge", "production")?.with(UpdateLb::TAGS, &["live"]),
        Method::Put,
        &format!("lbs/{LB}"),
        Some(r#"{"name":"edge","description":"production","tags":["live"]}"#),
        &lb(),
    )?;
    write(
        LbChange::Resize,
        || MigrateLb::request(LB, "LB-M"),
        Method::Post,
        &format!("lbs/{LB}/migrate"),
        Some(r#"{"type":"LB-M"}"#),
        &offer("LB-M"),
    )?;
    for (release, effect) in [
        (true, LbChange::DeleteReleasingIps),
        (false, LbChange::DeleteKeepingIps),
    ] {
        write(
            effect,
            || DeleteLb::request(LB, release),
            Method::Delete,
            &format!("lbs/{LB}?release_ip={release}"),
            None,
            "",
        )?;
    }
    Ok(())
}

#[test]
fn flexible_ip_lifecycle_and_experimental_transfer() -> Result<()> {
    write(
        LbChange::Provision,
        || {
            CreateIp::request()?
                .with(CreateIp::IS_IPV6, true)?
                .with(CreateIp::TAGS, &["blue"])?
                .with(CreateIp::PROJECT_ID, PROJECT)
        },
        Method::Post,
        "ips",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","is_ipv6":true,"tags":["blue"]}}"#
        )),
        &ip(),
    )?;
    write(
        LbChange::Replace,
        || {
            UpdateIp::request(IP)?
                .with(UpdateIp::REVERSE, "edge.example.test")?
                .with_null(UpdateIp::LB_ID)
        },
        Method::Patch,
        &format!("ips/{IP}"),
        Some(r#"{"reverse":"edge.example.test","lb_id":null}"#),
        &ip().replace(r#""lb_id""#, r#""reverse":"edge.example.test.","lb_id""#),
    )?;
    write(
        LbChange::ReleaseIp,
        || ReleaseIp::request(IP),
        Method::Delete,
        &format!("ips/{IP}"),
        None,
        "",
    )?;
    write(
        LbChange::Transfer,
        || TransferToIpam::request(IP),
        Method::Post,
        &format!("ips/{IP}/transfer-to-ipam"),
        Some("{}"),
        &format!(
            r#"{{"id":"{NET}","ip_address":"2001:db8::1","ip_srn":"srn://ipam.scw.eu/regions/fr-par/ips/{NET}"}}"#
        ),
    )
}

#[test]
fn attachments_and_regional_failover() -> Result<()> {
    let attached = lb().replace(
        r#""status""#,
        &format!(r#""ipam_ips":[{{"id":"{IP}","ip_address":"192.0.2.1","ip_srn":"srn://ipam.scw.eu/regions/fr-par/ips/{IP}"}}],"status""#),
    );
    write(
        LbChange::Add,
        || AttachIpamIP::request(LB, &[IP]),
        Method::Post,
        &format!("lbs/{LB}/attach-ipam-ip"),
        Some(&format!(r#"{{"ipam_ip_ids":["{IP}"]}}"#)),
        &attached,
    )?;
    write(
        LbChange::Failover,
        || MoveRegionalIpamIP::request(LB, IP),
        Method::Post,
        &format!("lbs/{LB}/move-regional-ipam-ip"),
        Some(&format!(r#"{{"ipam_id":"{IP}"}}"#)),
        "",
    )?;
    write(
        LbChange::Add,
        || AttachPrivateNetwork::request(LB, NET)?.with(AttachPrivateNetwork::IPAM_IDS, &[IP]),
        Method::Post,
        &format!("lbs/{LB}/attach-private-network"),
        Some(&format!(
            r#"{{"private_network_id":"{NET}","ipam_ids":["{IP}"]}}"#
        )),
        &network(),
    )?;
    write(
        LbChange::Remove,
        || DetachPrivateNetwork::request(LB, NET),
        Method::Post,
        &format!("lbs/{LB}/detach-private-network"),
        Some(&format!(r#"{{"private_network_id":"{NET}"}}"#)),
        "",
    )
}

#[test]
fn public_allocation_or_explicit_existing_address() -> Result<()> {
    let v4 = ip()
        .replace("2001:db8::1", "192.0.2.1")
        .replace("null", &format!(r#""{LB}""#));
    let assigned = offer("LB-S").replace(r#""status""#, &format!(r#""ip":[{v4}],"status""#));
    write(
        LbChange::Provision,
        || CreateLb::request("edge", true, "LB-S")?.with(CreateLb::PROJECT_ID, PROJECT),
        Method::Post,
        "lbs",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"edge","assign_flexible_ip":true,"type":"LB-S"}}"#
        )),
        &assigned,
    )?;
    write(
        LbChange::Provision,
        || {
            CreateLb::request("edge", false, "LB-S")?
                .with(CreateLb::PROJECT_ID, PROJECT)?
                .with(CreateLb::IP_IDS, &[IP])
        },
        Method::Post,
        "lbs",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"edge","assign_flexible_ip":false,"ip_ids":["{IP}"],"type":"LB-S"}}"#
        )),
        &assigned,
    )
}
