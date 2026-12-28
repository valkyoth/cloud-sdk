use super::*;

pub(super) fn scope(s: Subject<'_>, action: &str) -> Result<()> {
    match action {
        "ListServerTypes" | "ListVolumeTypes" => Ok(()),
        "ListDedicatedPools" | "GetDedicatedPool" | "ListDedicatedPoolServerTypes" => {
            organization(s).map(|_| ())
        }
        "GetResourceCounts" => {
            let field = if s.account().project().is_some() {
                "project_id"
            } else {
                "organization_id"
            };
            s.query(field).map(|_| ()).ok_or(ContractError::Scope)
        }
        _ => project(s).map(|_| ()),
    }
}

pub(super) fn read(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetDedicatedPool" => one(s, data, "dedicated-pools", "dedicated_pool_id"),
        "GetPlacementGroup" => one(s, data, "placement-groups", "placement_group_id"),
        "GetPrivateNetworkInterface" => one(
            s,
            data,
            "private-network-interfaces",
            "private_network_interface_id",
        ),
        "GetSecurityGroup" => one(s, data, "security-groups", "security_group_id"),
        "GetServer" => one(s, data, "servers", "server_id"),
        "GetTemplate" => one(s, data, "templates", "template_id"),
        "GetSnapshot" => one(s, data, "snapshots", "snapshot_id"),
        "GetVolume" => one(s, data, "volumes", "volume_id"),
        "ListDedicatedPools" => page(s, data, "dedicated_pools", "dedicated-pools"),
        "ListPlacementGroups" => page(s, data, "placement_groups", "placement-groups"),
        "ListPrivateNetworkInterfaces" => page(
            s,
            data,
            "private_network_interfaces",
            "private-network-interfaces",
        ),
        "ListSecurityGroups" => page(s, data, "security_groups", "security-groups"),
        "ListServers" => page(s, data, "servers", "servers"),
        "ListTemplates" => page(s, data, "templates", "templates"),
        "ListSnapshots" => page(s, data, "snapshots", "snapshots"),
        "ListVolumes" => page(s, data, "volumes", "volumes"),
        "ListVolumeTypes" => resources::page(data, "volume_types", "name", |typ| {
            typ.required("name")?.with_text(name)??;
            resources::constraints(typ, "min_size", "max_size")
        }),
        "ListServerTypes" | "ListDedicatedPoolServerTypes" | "ListServerCompatibleTypes" => {
            resources::page(data, "server_types", "name", |typ| {
                typ.required("name")?.with_text(name)??;
                resources::server_type(typ, "vcpu_count", "memory")
            })
        }
        "GetResourceCounts" => resources::counts(data, "servers", "gpu_servers", "servers_by_type"),
        "GetServerCloudInit" | "GetTemplateCloudInit" | "GetTemplateUserData" | "GetUserData" => {
            let expected = s
                .path("key")
                .map(Part::text)
                .transpose()?
                .unwrap_or("cloud-init");
            equal(data.required("key")?, expected)?;
            // The common validator verifies standard Base64 and the protected decoder
            // owns the text. Do not copy or interpret the user's boot instructions.
            data.required("content")?.with_text(|_| ())?;
            Ok(())
        }
        "ListTemplateUserDataKeys" | "ListUserDataKeys" => v1::strings(data, "keys", key),
        _ => Err(ContractError::Route),
    }
}

fn page(s: Subject<'_>, data: &Value, field: &str, kind: &str) -> Result<()> {
    resources::page(data, field, "id", |item| resource(s, item, kind))
}

pub(super) fn one(s: Subject<'_>, data: &Value, kind: &str, path: &str) -> Result<()> {
    matches_path(s, data, "id", path)?;
    resource(s, data, kind)
}

pub(super) fn resource(s: Subject<'_>, item: &Value, kind: &str) -> Result<()> {
    resources::identity(s, item, kind)?;
    if kind == "dedicated-pools" {
        equal(item.required("organization_id")?, organization(s)?)?;
        return Ok(());
    }
    equal(item.required("project_id")?, project(s)?)?;
    let filter = match kind {
        "servers" => "server_ids",
        "templates" => "template_ids",
        "volumes" => "volume_ids",
        "snapshots" => "snapshot_ids",
        "security-groups" => "security_group_ids",
        "placement-groups" => "placement_group_ids",
        "private-network-interfaces" => return interface(s, item),
        _ => return Err(ContractError::Route),
    };
    matches_filter(s, item.required("id")?, filter)?;
    match kind {
        "servers" => server(s, item),
        "templates" => template(item),
        "security-groups" => {
            check_array(item, "rules", network::rule)?;
            check_array(item, "default_rules", network::rule)
        }
        "snapshots" | "volumes" => {
            resources::size(item)?;
            check_text(
                item,
                &["server_id", "base_volume_id", "base_snapshot_id"],
                id,
            )?;
            for field in ["base_volume_id", "volume_type"] {
                if let Some(expected) = s.query(field) {
                    echo(item.required(field)?, expected)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn interface(s: Subject<'_>, item: &Value) -> Result<()> {
    network::nic(item)?;
    for (field, filter) in [
        ("server_id", "server_ids"),
        ("security_group_id", "security_group_ids"),
        ("private_network_id", "private_network_ids"),
    ] {
        if s.query(filter).is_some() {
            matches_filter(s, item.required(field)?, filter)?;
        }
    }
    if s.query("mac_addresses").is_some() {
        matches_filter(s, item.required("mac_address")?, "mac_addresses")?;
    }
    Ok(())
}

fn server(s: Subject<'_>, item: &Value) -> Result<()> {
    check_text(
        item,
        &["placement_group_id", "dedicated_pool_id", "boot_volume_id"],
        id,
    )?;
    if s.query("placement_group_ids").is_some() {
        matches_filter(
            s,
            item.required("placement_group_id")?,
            "placement_group_ids",
        )?;
    }
    if let Some(expected) = s.query("server_type") {
        echo(item.required("server_type")?, expected)?;
    }
    for field in ["volumes", "filesystems"] {
        check_array(item, field, |entry| entry.required("id")?.with_text(id)?)?;
    }
    check_array(item, "private_network_interfaces", network::nic)?;
    if let Some(interface) = optional(item, "public_network_interface")? {
        check_text(interface, &["security_group_id"], id)?;
        check_text(interface, &["mac_address"], network::mac)?;
        check_array(interface, "ips", |ip| {
            check_text(ip, &["id"], id)?;
            check_text(ip, &["provisioned_address"], network::cidr)
        })?;
    }
    if let Some(password) = optional(item, "windows_rdp_password")? {
        password.required("rdp_ssh_key_id")?.with_text(id)??;
        password
            .required("encrypted_password")?
            .with_text(|text| !text.is_empty())?
            .then_some(())
            .ok_or(ContractError::Missing)?;
    }
    Ok(())
}

fn template(item: &Value) -> Result<()> {
    check_text(
        item,
        &[
            "security_group_id",
            "placement_group_id",
            "windows_rdp_ssh_key_id",
        ],
        id,
    )?;
    check_array(item, "filesystem_ids", |node| node.with_text(id)?)?;
    check_array(item, "private_networks", |entry| {
        entry.required("private_network_id")?.with_text(id)??;
        check_text(entry, &["security_group_id"], id)
    })?;
    check_array(item, "volumes", |volume| {
        if optional(volume, "size")?.is_some() {
            resources::size(volume)?;
        }
        check_text(volume, &["base_snapshot_id"], id)?;
        check_text(volume, &["name", "image_label"], name)
    })?;
    Ok(())
}
