use super::*;

const MAC: &str = "02:00:00:00:00:ab";

fn device(mac: &str) -> Result<Record<'_, CustomResource>> {
    CustomResource::object()?
        .with(CustomResource::MAC_ADDRESS, mac)?
        .with(CustomResource::NAME, "vm")
}

#[test]
fn booking_and_custom_attachment_preserve_pool_and_device() -> Result<()> {
    let parent = observed_network(&network())?;
    let source = SourceInput::object()?.with(SourceInput::PRIVATE_NETWORK_ID, PN)?;
    let book = || BookIP::request(PROJECT, &source)?.with(BookIP::ADDRESS, "10.0.0.7");
    let _ = approve(VpcChange::BookIp(&book()?,&parent)).exchange(book()?,Method::Post,I,
        Some(&format!(r#"{{"project_id":"{PROJECT}","source":{{"private_network_id":"{PN}"}},"address":"10.0.0.7"}}"#)),&allocation());
    let path = format!("{I}/{IP_ID}");
    let from = device(MAC)?;
    let to = device("02:00:00:00:00:cd")?;
    let free = observed_ip(&allocation())?;
    let attach = || AttachIP::request(IP_ID, &from);
    let resource = r#"{"resource":{"mac_address":"02:00:00:00:00:ab","name":"vm"}}"#;
    let _ = approve(VpcChange::AttachIp(&attach()?, &free)).exchange(
        attach()?,
        Method::Post,
        &format!("{path}/attach"),
        Some(resource),
        &attached(),
    );
    let current = observed_ip(&attached())?;
    let move_ip = || MoveIP::request(IP_ID, &from, &to);
    let _ = approve(VpcChange::MoveIp(&move_ip()?,&current)).exchange(move_ip()?,Method::Post,&format!("{path}/move"),
        Some(r#"{"from_resource":{"mac_address":"02:00:00:00:00:ab","name":"vm"},"to_resource":{"mac_address":"02:00:00:00:00:cd","name":"vm"}}"#),
        &attached().replace(":ab",":cd"));
    let detach = || DetachIP::request(IP_ID, &from);
    let _ = approve(VpcChange::DetachIp(&detach()?, &current)).exchange(
        detach()?,
        Method::Post,
        &format!("{path}/detach"),
        Some(resource),
        &allocation(),
    );
    Ok(())
}

#[test]
fn update_reverse_records_and_release_individual_or_exact_set() -> Result<()> {
    let path = format!("{I}/{IP_ID}");
    let free = observed_ip(&allocation())?;
    let reverse = ReverseInput::object()?
        .with(ReverseInput::HOSTNAME, "host.example")?
        .with(ReverseInput::ADDRESS, "10.0.0.7")?;
    let reverses = [&reverse];
    let update = || {
        UpdateIP::request(IP_ID)?
            .with_null(UpdateIP::TAGS)?
            .with(UpdateIP::REVERSES, &reverses)
    };
    let response = allocation().replace(
        r#""is_ipv6""#,
        r#""tags":[],"reverses":[{"hostname":"host.example","address":"10.0.0.7"}],"is_ipv6""#,
    );
    let _ = approve(VpcChange::UpdateIp(&update()?, &free)).exchange(
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"tags":null,"reverses":[{"hostname":"host.example","address":"10.0.0.7"}]}"#),
        &response,
    );
    let _ = approve(VpcChange::ReleaseIp(&ReleaseIP::request(IP_ID)?, &free)).exchange(
        ReleaseIP::request(IP_ID)?,
        Method::Delete,
        &path,
        Some("{}"),
        "",
    );
    let other = cx().exchange(
        GetIP::request(PEER)?,
        Method::Get,
        &format!("{I}/{PEER}"),
        None,
        &allocation()
            .replace(IP_ID, PEER)
            .replace("10.0.0.7", "10.0.0.8"),
    );
    let batch = || ReleaseIPSet::request(&[IP_ID, PEER]);
    approve(VpcChange::ReleaseSet(&batch()?, &[&other, &free]))
        .rejects(&batch()?, ContractError::Scope);
    let _ = approve(VpcChange::ReleaseSet(&batch()?, &[&free, &other])).exchange(
        batch()?,
        Method::Post,
        "/ipam/v1/regions/fr-par/ip-sets/release",
        Some(&format!(r#"{{"ip_ids":["{IP_ID}","{PEER}"]}}"#)),
        "",
    );
    Ok(())
}

#[test]
fn disallow_invalid_pools_unusable_addresses_and_non_custom_resources() -> Result<()> {
    let pn = observed_network(&network())?;
    let source = SourceInput::object()?.with(SourceInput::PRIVATE_NETWORK_ID, PN)?;
    for (addr, err) in [
        ("10.0.0.0", ContractError::Scope),
        ("10.0.0.255", ContractError::Scope),
        ("10.0.1.3", ContractError::Scope),
        ("10.0.0.7/24", ContractError::Value),
        ("fd01::1", ContractError::Combination),
    ] {
        let req = BookIP::request(PROJECT, &source)?.with(BookIP::ADDRESS, addr)?;
        approve(VpcChange::BookIp(&req, &pn)).rejects(&req, err);
    }
    let public = SourceInput::object()?.with(SourceInput::REGIONAL, true)?;
    let req = BookIP::request(PROJECT, &public)?;
    approve(VpcChange::BookIp(&req, &pn)).rejects(&req, ContractError::Missing);
    let free = observed_ip(&allocation())?;
    let active = observed_ip(&attached())?;
    let managed = observed_ip(&attached().replace("custom", "instance_private_nic"))?;
    let from = device(MAC)?;
    let detach = DetachIP::request(IP_ID, &from)?;
    approve(VpcChange::DetachIp(&detach, &managed)).rejects(&detach, ContractError::Intent);
    let no_change = MoveIP::request(IP_ID, &from, &from)?;
    approve(VpcChange::MoveIp(&no_change, &active)).rejects(&no_change, ContractError::Combination);
    let stale = device("02:00:00:00:00:ef")?;
    let req = MoveIP::request(IP_ID, &stale, &from)?;
    approve(VpcChange::MoveIp(&req, &active)).rejects(&req, ContractError::Intent);
    let release = ReleaseIP::request(IP_ID)?;
    approve(VpcChange::ReleaseIp(&release, &active)).rejects(&release, ContractError::Intent);
    let empty = ReleaseIPSet::request(&[])?;
    approve(VpcChange::ReleaseSet(&empty, &[])).rejects(&empty, ContractError::Missing);
    let req = ReleaseIPSet::request(&[IP_ID, IP_ID])?;
    approve(VpcChange::ReleaseSet(&req, &[&free, &free])).rejects(&req, ContractError::Duplicate);
    let rev = ReverseInput::object()?
        .with(ReverseInput::HOSTNAME, "a.example")?
        .with(ReverseInput::ADDRESS, "10.0.1.7")?;
    let records = [&rev];
    let req = UpdateIP::request(IP_ID)?.with(UpdateIP::REVERSES, &records)?;
    approve(VpcChange::UpdateIp(&req, &free)).rejects(&req, ContractError::Scope);
    Ok(())
}
