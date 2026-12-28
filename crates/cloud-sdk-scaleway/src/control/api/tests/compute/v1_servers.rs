use super::*;
use ComputeEffect::*;
use ServerPower::*;
use v1::*;

#[test]
fn create_update_and_delete_use_three_different_decisions() -> Result<()> {
    let path = format!("{INSTANCE}/servers");
    let server = format!(r#"{{"server":{{{},"protected":true}}}}"#, owned());
    let disk = VolumeServerTemplate::object()?
        .with(VolumeServerTemplate::SIZE, 300_000_000_000)?
        .with(VolumeServerTemplate::VOLUME_TYPE, "l_ssd")?;
    let disks = [("0", &disk)];
    let create = CreateServer::request("my-new-instance", "GP1-S")?
        .with(CreateServer::PROJECT, PROJECT)?
        .with(CreateServer::IMAGE, "ubuntu_noble")?
        .with(CreateServer::ENABLE_IPV6, true)?
        .with(CreateServer::PROTECTED, true)?
        .with(CreateServer::VOLUMES, &disks)?;
    case().rejects(&create, ContractError::Intent);
    write(&review::<CreateServer>(&[])).created(create,&path,&format!(
        r#"{{"name":"my-new-instance","commercial_type":"GP1-S","image":"ubuntu_noble","volumes":{{"0":{{"size":300000000000,"volume_type":"l_ssd"}}}},"enable_ipv6":true,"project":"{PROJECT}","protected":true}}"#),&server)?;
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdateServer>(&[ID]).effects(&[Replace])).exchange(
        UpdateServer::request(ID)?
            .with_null(UpdateServer::PLACEMENT_GROUP)?
            .with(UpdateServer::TAGS, &["one"])?,
        Method::Patch,
        &path,
        Some(r#"{"tags":["one"],"placement_group":null}"#),
        &server,
    );
    let _ = write(
        &review::<UpdateServer>(&[ID])
            .effects(&[Resize])
            .server(Stopped, false, false),
    )
    .exchange(
        UpdateServer::request(ID)?.with(UpdateServer::COMMERCIAL_TYPE, "GP1-M")?,
        Method::Patch,
        &path,
        Some(r#"{"commercial_type":"GP1-M"}"#),
        &server,
    );
    let _ = write(&review::<DeleteServer>(&[ID]).server(Stopped, false, false)).exchange(
        DeleteServer::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn power_backup_terminate_and_network_migration_are_distinct_decisions() -> Result<()> {
    let path = format!("{INSTANCE}/servers/{ID}/action");
    let task = format!(
        r#"{{"task":{{"id":"{OTHER}","zone":"fr-par-1","progress":12,"status":"started","href_result":"https://untrusted.invalid"}}}}"#
    );
    for (action, state) in [
        ("poweron", Stopped),
        ("poweroff", Running),
        ("stop_in_place", Running),
        ("reboot", Running),
        ("terminate", Stopped),
    ] {
        let evidence = review::<ServerAction>(&[ID])
            .action(action)
            .server(state, false, false);
        let decision = if action == "terminate" {
            evidence.effects(&[Cascade])
        } else {
            evidence
        };
        let result = write(&decision).exchange(
            ServerAction::request(ID, action)?,
            Method::Post,
            &path,
            Some(&format!(r#"{{"action":"{action}"}}"#)),
            &task,
        );
        assert!(
            result
                .data()?
                .get(ServerActionResponse::TASK)?
                .required()?
                .get(Task::STATUS)?
                .required()?
                .inspect(|s| s == "started")?
        );
    }
    let backup = ServerActionRequestVolumeBackupTemplate::object()?;
    let _ = write(
        &review::<ServerAction>(&[ID])
            .action("backup")
            .server(Running, false, false),
    )
    .exchange(
        ServerAction::request(ID, "backup")?
            .with(ServerAction::NAME, "nightly")?
            .with(ServerAction::VOLUMES, &[(OTHER, &backup)])?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"action":"backup","name":"nightly","volumes":{{"{OTHER}":{{}}}}}}"#
        )),
        &task,
    );
    let _ = write(
        &review::<ServerAction>(&[ID])
            .action("enable_routed_ip")
            .server(Stopped, false, false)
            .effects(&[RoutedIp]),
    )
    .exchange(
        ServerAction::request(ID, "enable_routed_ip")?.with(ServerAction::DISABLE_IPV6, false)?,
        Method::Post,
        &path,
        Some(r#"{"action":"enable_routed_ip","disable_ipv6":false}"#),
        &task,
    );
    Ok(())
}

#[test]
fn observed_attachment_edges_are_directional() -> Result<()> {
    let path = format!("{INSTANCE}/servers/{ID}");
    let server = format!(r#"{{"server":{{{}}}}}"#, owned());
    let _ = write(&review::<AttachServerVolume>(&[ID]).attachment(OTHER, None)).exchange(
        AttachServerVolume::request(ID, OTHER)?
            .with(AttachServerVolume::VOLUME_TYPE, "sbs_volume")?,
        Method::Post,
        &format!("{path}/attach-volume"),
        Some(&format!(
            r#"{{"volume_id":"{OTHER}","volume_type":"sbs_volume"}}"#
        )),
        &server,
    );
    let _ = write(&review::<DetachServerVolume>(&[ID]).attachment(OTHER, Some(ID))).exchange(
        DetachServerVolume::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/detach-volume"),
        Some(&format!(r#"{{"volume_id":"{OTHER}"}}"#)),
        &server,
    );
    let file = format!(r#"{{"filesystem_id":"{OTHER}"}}"#);
    let _ = write(&review::<AttachServerFileSystem>(&[ID]).attachment(OTHER, None)).exchange(
        AttachServerFileSystem::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/attach-filesystem"),
        Some(&file),
        &server,
    );
    let _ = write(&review::<DetachServerFileSystem>(&[ID]).attachment(OTHER, Some(ID))).exchange(
        DetachServerFileSystem::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/detach-filesystem"),
        Some(&file),
        &server,
    );
    let _ = write(&review::<DeleteServerUserData>(&[ID, "boot"])).exchange(
        DeleteServerUserData::request(ID, "boot")?,
        Method::Delete,
        &format!("{path}/user_data/boot"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn stale_targets_power_state_and_malformed_task_data_fail_closed() -> Result<()> {
    let delete = DeleteServer::request(ID)?;
    for (state, protected) in [(Running, false), (Stopped, true), (StoppedInPlace, false)] {
        write(&review::<DeleteServer>(&[ID]).server(state, protected, false))
            .rejects(&delete, ContractError::Intent);
    }
    write(&review::<DeleteServer>(&[OTHER]).server(Stopped, false, false))
        .rejects(&delete, ContractError::Intent);
    write(&review::<UpdateServer>(&[ID]).server(Stopped, false, false))
        .rejects(&delete, ContractError::Intent);
    let terminate = ServerAction::request(ID, "terminate")?;
    let evidence = review::<ServerAction>(&[ID])
        .action("terminate")
        .server(Stopped, false, false);
    write(&evidence).rejects(&terminate, ContractError::Intent);
    write(&evidence.effects(&[Cascade]).action("poweron"))
        .rejects(&terminate, ContractError::Intent);
    write(&evidence.effects(&[Cascade])).rejects(
        &terminate.with(ServerAction::NAME, "wrong")?,
        ContractError::Combination,
    );
    write(&review::<AttachServerVolume>(&[ID]).attachment(OTHER, Some(ID))).rejects(
        &AttachServerVolume::request(ID, OTHER)?,
        ContractError::Intent,
    );
    write(&review::<DetachServerFileSystem>(&[ID]).attachment(OTHER, None)).rejects(
        &DetachServerFileSystem::request(ID, OTHER)?,
        ContractError::Intent,
    );
    let start = evidence.action("poweron");
    for body in [
        format!(
            r#"{{"task":{{"id":"{OTHER}","status":"started","zone":"fr-par-1","progress":101}}}}"#
        ),
        format!(r#"{{"task":{{"id":"{OTHER}","status":"success","zone":"nl-ams-1"}}}}"#),
        format!(
            r#"{{"task":{{"id":"{OTHER}","status":"failure","zone":"fr-par-1","started_at":"2026-02-01T10:00:00Z","terminated_at":"2026-01-01T00:00:00Z"}}}}"#
        ),
        String::from(r#"{"task":{}}"#),
    ] {
        write(&start).malformed(
            ServerAction::request(ID, "poweron")?,
            Method::Post,
            &format!("{INSTANCE}/servers/{ID}/action"),
            r#"{"action":"poweron"}"#,
            &body,
        )?;
    }
    Ok(())
}
