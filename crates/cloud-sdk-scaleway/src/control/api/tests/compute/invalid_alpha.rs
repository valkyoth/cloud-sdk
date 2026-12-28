use super::*;
use ComputeEffect::*;
use ServerPower::*;
use alpha::*;

#[test]
fn wrong_version_or_inconsistent_server_evidence_does_not_authorize_actions() -> Result<()> {
    let delete = DeleteServer::request(ID)?;
    let v1 = review::<v1::DeleteServer>(&[ID])
        .effects(&[Cascade])
        .server(Stopped, false, false);
    write(&v1).rejects(&delete, ContractError::Intent);
    let allowed = review::<DeleteServer>(&[ID])
        .server(Stopped, false, false)
        .effects(&[Cascade]);
    write(&allowed.server(Stopped, true, false)).rejects(&delete, ContractError::Intent);
    write(&allowed.server(Running, false, false)).rejects(&delete, ContractError::Combination);
    write(&allowed).rejects(
        &delete
            .with(DeleteServer::DELETE_ALL_IPS, false)?
            .with(DeleteServer::DELETE_IP_IDS, &[OTHER])?,
        ContractError::Combination,
    );
    let start = review::<StartServer>(&[ID]).server(Stopped, false, false);
    write(&start.server(Running, false, false))
        .rejects(&StartServer::request(ID)?, ContractError::Combination);
    for invalid in [
        format!(r#"{{"server":{{{}}}}}"#, owned()),
        format!(r#"{{{}}}"#, zonal().replace(ID, OTHER)),
        format!(
            r#"{{{},"srn":"srn://instance.fr-par/zones/fr-par-1/templates/{ID}"}}"#,
            zonal()
        ),
        format!(
            r#"{{{},"windows_rdp_password":{{"rdp_ssh_key_id":"{OTHER}"}}}}"#,
            zonal()
        ),
    ] {
        write(&start).malformed(
            StartServer::request(ID)?,
            Method::Post,
            &format!("{ALPHA}/servers/{ID}/start"),
            "{}",
            &invalid,
        )?;
    }
    let cascade = review::<StopAndDeleteServer>(&[ID])
        .server(Running, false, false)
        .effects(&[Replace, Cascade]);
    write(&cascade).rejects(
        &StopAndDeleteServer::request(ID)?.with_null(StopAndDeleteServer::DELETE_ALL_VOLUMES)?,
        ContractError::Value,
    );
    write(&cascade).rejects(
        &StopAndDeleteServer::request(ID)?.with(StopAndDeleteServer::DELETE_IP_IDS, &[ID, ID])?,
        ContractError::Duplicate,
    );
    Ok(())
}

#[test]
fn incomplete_or_repeated_volumes_and_addresses_fail_before_dispatch() -> Result<()> {
    use CreateServerRequestPublicNetworkInterface as Public;
    use CreateServerRequestServerIP as Ip;
    use CreateServerRequestServerVolume as Disk;
    let approval = review::<CreateServer>(&[]).effects(&[NetworkPolicy]);
    for (disk, error) in [
        (
            Disk::object()?.with(Disk::VOLUME_TYPE, "sbs")?,
            ContractError::Missing,
        ),
        (
            Disk::object()?.with(Disk::VOLUME_ID, OTHER)?,
            ContractError::Missing,
        ),
        (
            Disk::object()?
                .with(Disk::VOLUME_TYPE, "l_ssd")?
                .with(Disk::VOLUME_ID, OTHER)?,
            ContractError::Duplicate,
        ),
    ] {
        let disks = [&disk, &disk];
        let create = CreateServer::request(PROJECT, "build", "GP1-S")?
            .with(CreateServer::VOLUMES, &disks)?;
        write(&approval).rejects(&create, error);
    }
    let ip = Ip::object()?;
    let addresses = [&ip];
    let public = Public::object()?.with(Public::IPS, &addresses)?;
    write(&approval).rejects(
        &CreateServer::request(PROJECT, "build", "GP1-S")?
            .with(CreateServer::PUBLIC_NETWORK_INTERFACE, &public)?,
        ContractError::Missing,
    );
    let boot = AttachServerVolume::request(ID, OTHER, "scratch", true)?;
    write(
        &review::<AttachServerVolume>(&[ID])
            .effects(&[Replace])
            .server(Stopped, false, false)
            .attachment(OTHER, None),
    )
    .rejects(&boot, ContractError::Combination);
    let scratch = volume::CreateVolume::request(PROJECT, "scratch", "scratch")?
        .with(volume::CreateVolume::BASE_SNAPSHOT_ID, OTHER)?;
    write(&review::<volume::CreateVolume>(&[])).rejects(&scratch, ContractError::Combination);
    write(&review::<UpdateTemplate>(&[ID]).effects(&[Replace])).rejects(
        &UpdateTemplate::request(ID)?.with(
            UpdateTemplate::UPDATE_VOLUMES,
            &UpdateTemplateRequestUpdateVolumes::object()?,
        )?,
        ContractError::Missing,
    );
    write(&review::<CreateTemplate>(&[]).effects(&[NetworkPolicy])).rejects(
        &CreateTemplate::request(PROJECT, "too-many", "GP1-S", u32::MAX, 1)?,
        ContractError::Limit,
    );
    Ok(())
}

#[test]
fn group_rules_require_real_ids_complete_ranges_and_unambiguous_precedence() -> Result<()> {
    use SecurityGroupRuleConfig as Rule;
    use SecurityGroupRulePortRangeInput as Ports;
    let modify = review::<UpdateSecurityGroupRule>(&[ID]).effects(&[NetworkPolicy]);
    for (start, end, protocol, error) in [
        (80, 79, "tcp", ContractError::Combination),
        (443, 65536, "tcp", ContractError::Value),
        (443, 443, "icmp", ContractError::Combination),
    ] {
        let ports = Ports::object()?
            .with(Ports::START, start)?
            .with(Ports::END, end)?;
        let patch = UpdateSecurityGroupRule::request(ID)?
            .with(UpdateSecurityGroupRule::PROTOCOL, protocol)?
            .with(UpdateSecurityGroupRule::SOURCE_PORTS, &ports)?;
        write(&modify).rejects(&patch, error);
    }
    write(&modify).rejects(
        &UpdateSecurityGroupRule::request(ID)?.with(UpdateSecurityGroupRule::POSITION, 0)?,
        ContractError::Value,
    );
    write(&modify).rejects(
        &UpdateSecurityGroupRule::request(ID)?
            .with(UpdateSecurityGroupRule::SOURCE_IP_RANGE, "2001:db8::/32")?
            .with(
                UpdateSecurityGroupRule::DESTINATION_IP_RANGE,
                "192.0.2.0/24",
            )?,
        ContractError::Combination,
    );
    let rule = Rule::object()?
        .with(Rule::PROTOCOL, "any")?
        .with(Rule::DIRECTION, "inbound")?
        .with(Rule::ACTION, "drop")?
        .with(Rule::POSITION, 1)?;
    let rules = [&rule, &rule];
    write(&review::<AddSecurityGroupRules>(&[]).effects(&[NetworkPolicy])).rejects(
        &AddSecurityGroupRules::request(ID, &rules)?,
        ContractError::Duplicate,
    );
    write(&review::<DeleteSecurityGroupRules>(&[]).effects(&[NetworkPolicy, Replace])).rejects(
        &DeleteSecurityGroupRules::request(&[])?,
        ContractError::Missing,
    );
    Ok(())
}
