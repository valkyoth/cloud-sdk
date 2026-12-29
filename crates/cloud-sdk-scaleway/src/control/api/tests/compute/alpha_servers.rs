use super::*;
use ComputeEffect::*;
use ServerPower::*;
use alpha::*;

#[test]
fn quickstart_uses_tagged_lists_not_the_v1_disk_map() -> Result<()> {
    use CreateServerRequestBookIP as Book;
    use CreateServerRequestCreateVolume as New;
    use CreateServerRequestPublicNetworkInterface as Public;
    use CreateServerRequestServerIP as Ip;
    use CreateServerRequestServerVolume as Disk;

    let book = Book::object()?.with(Book::TYPE_, "zonal_ipv4")?;
    let ipv4 = Ip::object()?.with(Ip::NEW_IP, &book)?;
    let reserved = Ip::object()?.with(Ip::IPAM_IP_ID, ID)?;
    let ips = [&ipv4, &reserved];
    let public = Public::object()?.with(Public::IPS, &ips)?;
    let root = New::object()?
        .with(New::NAME, "my-new-volume")?
        .with(New::IMAGE_LABEL, "ubuntu_noble")?;
    let boot = Disk::object()?
        .with(Disk::VOLUME_TYPE, "l_ssd")?
        .with(Disk::NEW_VOLUME, &root)?;
    let data = Disk::object()?
        .with(Disk::VOLUME_TYPE, "sbs")?
        .with(Disk::VOLUME_ID, OTHER)?;
    let disks = [&boot, &data];
    let create = CreateServer::request(PROJECT, "my-new-instance", "GP1-S")?
        .with(CreateServer::PUBLIC_NETWORK_INTERFACE, &public)?
        .with(CreateServer::VOLUMES, &disks)?;
    let decision = review::<CreateServer>(&[]);
    write(&decision).rejects(&create, ContractError::Intent);
    let _ = write(&decision.effects(&[NetworkPolicy])).exchange(create,
        Method::Post, &format!("{ALPHA}/servers"),
        Some(&format!(concat!(
            r#"{{"project_id":"{}","name":"my-new-instance","server_type":"GP1-S","#,
            r#""volumes":[{{"volume_type":"l_ssd","new_volume":{{"name":"my-new-volume","image_label":"ubuntu_noble"}}}},"#,
            r#"{{"volume_type":"sbs","volume_id":"{}"}}],"public_network_interface":{{"ips":["#,
            r#"{{"new_ip":{{"type":"zonal_ipv4"}}}},{{"ipam_ip_id":"{}"}}]}}}}"#),PROJECT,OTHER,ID)),
        &format!(r#"{{{},"name":"my-new-instance","server_type":"GP1-S","status":"stopped"}}"#,zonal()));
    Ok(())
}

#[test]
fn cdrom_is_an_explicit_device_choice_not_a_synthesized_default() -> Result<()> {
    let expected = ["unknown_cdrom_option", "default", "enabled", "disabled"];
    for choices in [
        CreateServer::CDROM_OPTION.choices(),
        UpdateServer::CDROM_OPTION.choices(),
        CreateTemplate::CDROM_OPTION.choices(),
        UpdateTemplate::CDROM_OPTION.choices(),
    ] {
        assert_eq!(choices, expected);
    }
    let path = format!("{ALPHA}/servers/{ID}");
    let review = review::<UpdateServer>(&[ID]).server(Stopped, false, false);
    let case = write(&review);
    for setting in ["default", "enabled", "disabled"] {
        let response = case.exchange(
            UpdateServer::request(ID)?.with(UpdateServer::CDROM_OPTION, setting)?,
            Method::Patch,
            &path,
            Some(&format!(r#"{{"cdrom_option":"{setting}"}}"#)),
            &format!(r#"{{{},"cdrom_option":"{setting}"}}"#, zonal()),
        );
        response
            .data()?
            .get(Server::CDROM_OPTION)?
            .required()?
            .inspect(|v| assert_eq!(v, setting))?;
    }
    let unknown =
        UpdateServer::request(ID)?.with(UpdateServer::CDROM_OPTION, "unknown_cdrom_option")?;
    case.rejects(&unknown, ContractError::Value);
    Ok(())
}

#[test]
fn resize_and_delete_with_explicit_resource_selection() -> Result<()> {
    let path = format!("{ALPHA}/servers/{ID}");
    let update = UpdateServer::request(ID)?
        .with(UpdateServer::SERVER_TYPE, "GP1-M")?
        .with(UpdateServer::PROTECTED, false)?;
    let resize = review::<UpdateServer>(&[ID])
        .server(Stopped, true, false)
        .effects(&[Resize]);
    write(&resize).rejects(&update, ContractError::Intent);
    let _ = write(&resize.effects(&[Resize, RemoveProtection])).exchange(
        update,
        Method::Patch,
        &path,
        Some(r#"{"server_type":"GP1-M","protected":false}"#),
        &format!(r#"{{{},"server_type":"GP1-M"}}"#, zonal()),
    );
    let delete = DeleteServer::request(ID)?
        .with(DeleteServer::DELETE_ALL_IPS, false)?
        .with(DeleteServer::DELETE_VOLUME_IDS, &[OTHER])?
        .with(DeleteServer::KEEP_ALL_PRIVATE_NICS, true)?;
    let stop = StopAndDeleteServer::request(ID)?
        .with(StopAndDeleteServer::DELETE_IP_IDS, &[OTHER])?
        .with(StopAndDeleteServer::DELETE_ALL_VOLUMES, false)?
        .with(StopAndDeleteServer::KEEP_ALL_PRIVATE_NICS, true)?;
    let decision = review::<DeleteServer>(&[ID]).server(Stopped, false, false);
    write(&decision).rejects(&delete, ContractError::Intent);
    let _ = write(&decision.effects(&[Cascade])).exchange(
        delete,
        Method::Delete,
        &format!(
            "{path}?delete_all_ips=false&delete_volume_ids={OTHER}&keep_all_private_nics=true"
        ),
        None,
        "",
    );
    let _ = write(&review::<StopAndDeleteServer>(&[ID]).server(Running,false,false).effects(&[Cascade])).exchange(
        stop, Method::Post, &format!("{path}/stop-and-delete"),
        Some(&format!(r#"{{"delete_ip_ids":["{OTHER}"],"delete_all_volumes":false,"keep_all_private_nics":true}}"#)),
        &format!(r#"{{{},"status":"stopping"}}"#, zonal()));
    Ok(())
}

#[test]
fn power_operations_each_have_their_own_post_and_empty_json_object() -> Result<()> {
    let path = format!("{ALPHA}/servers/{ID}");
    let server = format!(r#"{{{},"status":"starting"}}"#, zonal());
    let _ = write(&review::<StartServer>(&[ID]).server(Stopped, false, false)).exchange(
        StartServer::request(ID)?,
        Method::Post,
        &format!("{path}/start"),
        Some("{}"),
        &server,
    );
    let _ = write(&review::<StopServer>(&[ID]).server(Paused, false, false)).exchange(
        StopServer::request(ID)?,
        Method::Post,
        &format!("{path}/stop"),
        Some("{}"),
        &format!(r#"{{{},"status":"stopping"}}"#, zonal()),
    );
    let _ = write(&review::<PauseServer>(&[ID]).server(Running, false, false)).exchange(
        PauseServer::request(ID)?,
        Method::Post,
        &format!("{path}/pause"),
        Some("{}"),
        &format!(r#"{{{},"status":"pausing"}}"#, zonal()),
    );
    let _ = write(&review::<RebootServer>(&[ID]).server(Paused, false, false)).exchange(
        RebootServer::request(ID)?,
        Method::Post,
        &format!("{path}/reboot"),
        Some("{}"),
        &format!(r#"{{{},"status":"rebooting"}}"#, zonal()),
    );
    let spot = review::<StartSpotServer>(&[ID]).server(Stopped, false, false);
    let call = StartSpotServer::request(ID)?;
    write(&spot).rejects(&call, ContractError::Intent);
    let _ = Case {
        intent: Intent::default().experimental().sensitive().compute(&spot),
        ..case()
    }
    .exchange(
        call,
        Method::Post,
        &format!("{path}/start-spot"),
        Some("{}"),
        &server,
    );
    Ok(())
}

#[test]
fn public_addresses_and_private_interfaces_bind_the_observed_server() -> Result<()> {
    let path = format!("{ALPHA}/servers/{ID}");
    let server = format!(r#"{{{}}}"#, zonal());
    let attach = AttachServerIP::request(ID, OTHER, true, true)?;
    let move_ip = review::<AttachServerIP>(&[ID])
        .attachment(OTHER, Some("55555555-5555-4555-8555-555555555555"));
    write(&move_ip).rejects(&attach, ContractError::Intent);
    let _ = write(&move_ip.effects(&[Move])).exchange(
        attach,
        Method::Post,
        &format!("{path}/attach-ip"),
        Some(&format!(
            r#"{{"ip_id":"{OTHER}","default":true,"move_allowed":true}}"#
        )),
        &server,
    );
    let body = format!(r#"{{"ip_id":"{OTHER}"}}"#);
    let _ = write(&review::<SetServerDefaultIP>(&[ID]).attachment(OTHER, Some(ID))).exchange(
        SetServerDefaultIP::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/set-default-ip"),
        Some(&body),
        &server,
    );
    let _ = write(&review::<DetachServerIP>(&[ID]).attachment(OTHER, Some(ID))).exchange(
        DetachServerIP::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/detach-ip"),
        Some(&body),
        &server,
    );
    let body = format!(r#"{{"private_network_interface_id":"{OTHER}"}}"#);
    let _ = write(&review::<AttachServerPrivateNetworkInterface>(&[ID]).attachment(OTHER, None))
        .exchange(
            AttachServerPrivateNetworkInterface::request(ID, OTHER)?,
            Method::Post,
            &format!("{path}/attach-private-network-interface"),
            Some(&body),
            &server,
        );
    let _ =
        write(&review::<DetachServerPrivateNetworkInterface>(&[ID]).attachment(OTHER, Some(ID)))
            .exchange(
                DetachServerPrivateNetworkInterface::request(ID, OTHER)?,
                Method::Post,
                &format!("{path}/detach-private-network-interface"),
                Some(&body),
                &server,
            );
    Ok(())
}

#[test]
fn disk_and_filesystem_paths_are_not_interchangeable() -> Result<()> {
    let path = format!("{ALPHA}/servers/{ID}");
    let server = format!(r#"{{{}}}"#, zonal());
    let _ = write(
        &review::<AttachServerVolume>(&[ID])
            .attachment(OTHER, None)
            .effects(&[Replace])
            .server(Stopped, false, false),
    )
    .exchange(
        AttachServerVolume::request(ID, OTHER, "sbs", true)?,
        Method::Post,
        &format!("{path}/attach-volume"),
        Some(&format!(
            r#"{{"volume_id":"{OTHER}","volume_type":"sbs","boot_volume":true}}"#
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
    let body = format!(r#"{{"filesystem_id":"{OTHER}"}}"#);
    let _ = write(&review::<AttachServerFileSystem>(&[ID]).attachment(OTHER, None)).exchange(
        AttachServerFileSystem::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/attach-filesystem"),
        Some(&body),
        &server,
    );
    let _ = write(&review::<DetachServerFileSystem>(&[ID]).attachment(OTHER, Some(ID))).exchange(
        DetachServerFileSystem::request(ID, OTHER)?,
        Method::Post,
        &format!("{path}/detach-filesystem"),
        Some(&body),
        &server,
    );
    Ok(())
}
