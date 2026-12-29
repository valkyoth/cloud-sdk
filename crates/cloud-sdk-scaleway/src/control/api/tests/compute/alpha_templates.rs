use super::*;
use ComputeEffect::*;
use alpha::*;

#[test]
fn autoscaling_quickstart_template_and_explicit_nested_replacement() -> Result<()> {
    use CreateTemplateRequestPrivateNetworkTemplateInput as Network;
    use CreateTemplateRequestVolumeTemplateInput as Disk;
    use UpdateTemplateRequestUpdatePrivateNetworks as Networks;
    use UpdateTemplateRequestUpdateVolumes as Disks;

    let root = Disk::object()?
        .with(Disk::NAME, "boot volume")?
        .with(Disk::IMAGE_LABEL, "ubuntu_noble")?
        .with(Disk::VOLUME_TYPE, "sbs")?;
    let volumes = [&root];
    let private = Network::object()?.with(Network::PRIVATE_NETWORK_ID, OTHER)?;
    let networks = [&private];
    let create = CreateTemplate::request(PROJECT, "my_template", "PLAY2-NANO", 0, 0)?
        .with(CreateTemplate::VOLUMES, &volumes)?
        .with(CreateTemplate::PRIVATE_NETWORKS, &networks)?
        .with(CreateTemplate::CDROM_OPTION, "enabled")?;
    let path = format!("{ALPHA}/templates");
    let disk = r#"{"volume_type":"sbs","name":"boot volume","image_label":"ubuntu_noble"}"#;
    let network = format!(r#"{{"private_network_id":"{OTHER}"}}"#);
    let common = format!(
        r#""name":"my_template","server_type":"PLAY2-NANO","volumes":[{disk}],"private_networks":[{network}]"#
    );
    let template = format!(r#"{{{},{common},"cdrom_option":"enabled"}}"#, zonal());
    let created = write(&review::<CreateTemplate>(&[]).effects(&[NetworkPolicy])).exchange(
        create,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}",{common},"public_ip_v4_count":0,"public_ip_v6_count":0,"cdrom_option":"enabled"}}"#
        )),
        &template,
    );
    created
        .data()?
        .get(Template::CDROM_OPTION)?
        .required()?
        .inspect(|v| assert_eq!(v, "enabled"))?;
    let path = format!("{path}/{ID}");
    let disks = Disks::object()?.with(Disks::VOLUMES, &volumes)?;
    let private = Networks::object()?.with(Networks::PRIVATE_NETWORKS, &networks)?;
    let patch = UpdateTemplate::request(ID)?
        .with(UpdateTemplate::UPDATE_VOLUMES, &disks)?
        .with(UpdateTemplate::UPDATE_PRIVATE_NETWORKS, &private)?;
    let review_patch = review::<UpdateTemplate>(&[ID]);
    write(&review_patch.effects(&[NetworkPolicy])).rejects(&patch, ContractError::Intent);
    let _ = write(&review_patch.effects(&[Replace,NetworkPolicy])).exchange(
        patch, Method::Patch, &path, Some(&format!(
            r#"{{"update_volumes":{{"volumes":[{disk}]}},"update_private_networks":{{"private_networks":[{network}]}}}}"#)), &template);
    let _ = write(&review::<CreateServerFromTemplate>(&[ID])).exchange(
        CreateServerFromTemplate::request(ID, "worker-1")?,
        Method::Post,
        &format!("{path}/create-server"),
        Some(r#"{"name":"worker-1"}"#),
        &format!(
            r#"{{{},"name":"worker-1","server_type":"PLAY2-NANO"}}"#,
            zonal().replace(ID, OTHER)
        ),
    );
    let _ = write(&review::<DeleteTemplate>(&[ID])).exchange(
        DeleteTemplate::request(ID)?,
        Method::Delete,
        &path,
        Some("{}"),
        "",
    );
    Ok(())
}

#[test]
fn template_boot_bytes_stay_redacted_and_replace_requires_an_explicit_decision() -> Result<()> {
    let path = format!("{ALPHA}/templates/{ID}/user-data");
    let request = SetTemplateCloudInit::request(ID, b"boot\n")?;
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    let evidence = review::<SetTemplateCloudInit>(&[ID]);
    write(&evidence).rejects(&request, ContractError::Intent);
    let sensitive = evidence.effects(&[Replace]);
    Case {
        intent: Intent::default().compute(&sensitive),
        ..case()
    }
    .rejects(&request, ContractError::Intent);
    let _ = write(&sensitive).exchange(
        request,
        Method::Put,
        &format!("{path}/cloud-init"),
        Some(r#"{"content":"Ym9vdAo="}"#),
        "",
    );
    let path = format!("{path}/app%20config");
    let _ = write(&review::<SetTemplateUserData>(&[ID, "app config"]).effects(&[Replace]))
        .exchange(
            SetTemplateUserData::request(ID, "app config", &[0, 255, 1])?,
            Method::Put,
            &path,
            Some(r#"{"content":"AP8B"}"#),
            "",
        );
    let _ = write(&review::<DeleteTemplateUserData>(&[ID, "app config"])).exchange(
        DeleteTemplateUserData::request(ID, "app config")?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn server_json_user_data_cannot_alias_the_cloud_init_rpc() -> Result<()> {
    let path = format!("{ALPHA}/servers/{ID}/user-data");
    let _ = write(&review::<SetServerCloudInit>(&[ID]).effects(&[Replace])).exchange(
        SetServerCloudInit::request(ID, b"boot\n")?,
        Method::Put,
        &format!("{path}/cloud-init"),
        Some(r#"{"content":"Ym9vdAo="}"#),
        "",
    );
    let _ = write(&review::<SetUserData>(&[ID, "app"]).effects(&[Replace])).exchange(
        SetUserData::request(ID, "app", &[255, 254])?,
        Method::Put,
        &format!("{path}/app"),
        Some(r#"{"content":"//4="}"#),
        "",
    );
    let _ = write(&review::<DeleteUserData>(&[ID, "app"])).exchange(
        DeleteUserData::request(ID, "app")?,
        Method::Delete,
        &format!("{path}/app"),
        None,
        "",
    );
    write(&review::<SetUserData>(&[ID, "cloud-init"]).effects(&[Replace])).rejects(
        &SetUserData::request(ID, "cloud-init", b"no")?,
        ContractError::Route,
    );
    write(&review::<SetTemplateUserData>(&[ID, "app"]).effects(&[Replace])).rejects(
        &SetTemplateUserData::request(ID, "app", &[])?,
        ContractError::Missing,
    );
    Ok(())
}
