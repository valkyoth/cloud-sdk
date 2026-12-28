use super::*;
use core::net::IpAddr;

pub(super) fn scope(s: Subject<'_>, action: &str) -> Result<()> {
    match action {
        "ListServersTypes"
        | "ListVolumesTypes"
        | "GetServerTypesAvailability"
        | "ListDefaultSecurityGroupRules" => Ok(()),
        "GetImage" if s.account() == AccountScope::Unscoped => Ok(()),
        "ListImages"
            if s.account() == AccountScope::Unscoped
                && matches!(s.query("public"), Some(Part::Bool(true))) =>
        {
            Ok(())
        }
        "GetDashboard"
        | "ListImages"
        | "ListIps"
        | "ListPlacementGroups"
        | "ListSecurityGroups"
        | "ListServers"
        | "ListSnapshots"
        | "ListVolumes" => {
            let field = if s.account().project().is_some() {
                "project"
            } else {
                "organization"
            };
            s.query(field).map(|_| ()).ok_or(ContractError::Scope)
        }
        _ => project(s).map(|_| ()),
    }
}

pub(super) fn read(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetDashboard" => resources::counts(
            data.required("dashboard")?,
            "servers_count",
            "running_servers_count",
            "servers_by_types",
        ),
        "GetImage" => one(s, data, "image", "image_id"),
        "GetIp" => ip(s, data.required("ip")?),
        "GetPlacementGroup" => one(s, data, "placement_group", "placement_group_id"),
        "GetPlacementGroupServers" => members(data),
        "GetPrivateNIC" => one(s, data, "private_nic", "private_nic_id"),
        "GetSecurityGroup" => one(s, data, "security_group", "security_group_id"),
        "GetSecurityGroupRule" => one(s, data, "rule", "security_group_rule_id"),
        "GetServer" => one(s, data, "server", "server_id"),
        "GetSnapshot" => one(s, data, "snapshot", "snapshot_id"),
        "GetVolume" => one(s, data, "volume", "volume_id"),
        "ListDefaultSecurityGroupRules" => {
            for item in data.required("rules")?.array()? {
                network::rule(item)?;
                if item.get("zone")?.is_some() {
                    resources::zone(s, item)?;
                }
            }
            Ok(())
        }
        "ListImages" => page(s, data, "images", "image"),
        "ListIps" => page(s, data, "ips", "ip"),
        "ListPlacementGroups" => page(s, data, "placement_groups", "placement_group"),
        "ListPrivateNICs" => page(s, data, "private_nics", "private_nic"),
        "ListSecurityGroups" => page(s, data, "security_groups", "security_group"),
        "ListSecurityGroupRules" => page(s, data, "rules", "rule"),
        "ListServers" => page(s, data, "servers", "server"),
        "ListSnapshots" => page(s, data, "snapshots", "snapshot"),
        "ListVolumes" => page(s, data, "volumes", "volume"),
        "ListServersTypes" | "GetServerTypesAvailability" | "ListVolumesTypes" => {
            catalog(data, action)
        }
        "ListServerUserData" => strings(data, "user_data", key),
        "ListServerActions" => strings(data, "actions", name),
        "GetServerCompatibleTypes" => strings(data, "compatible_types", name),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn strings(data: &Value, field: &str, check: fn(&str) -> Result<()>) -> Result<()> {
    for entry in data.required(field)?.array()? {
        entry.with_text(check)??;
    }
    Ok(())
}

pub(super) fn members(data: &Value) -> Result<()> {
    for server in data.required("servers")?.array()? {
        server.required("id")?.with_text(id)??;
    }
    Ok(())
}

fn catalog(data: &Value, action: &str) -> Result<()> {
    let field = if action == "ListVolumesTypes" {
        "volumes"
    } else {
        "servers"
    };
    output::visit(data.required(field)?, |label, item| {
        name(label)?;
        match action {
            "ListServersTypes" => resources::server_type(item, "ncpus", "ram"),
            "GetServerTypesAvailability" => item.required("availability")?.with_text(name)?,
            _ => resources::constraints(item.required("constraints")?, "min", "max"),
        }
    })
}

pub(super) fn one(s: Subject<'_>, data: &Value, field: &str, path: &str) -> Result<()> {
    let value = data.required(field)?;
    matches_path(s, value, "id", path)?;
    resource(s, value, field)
}

fn page(s: Subject<'_>, data: &Value, field: &str, kind: &str) -> Result<()> {
    resources::page(data, field, "id", |item| resource(s, item, kind))
}

pub(super) fn resource(s: Subject<'_>, item: &Value, kind: &str) -> Result<()> {
    let label = match kind {
        "server" => "servers",
        "placement_group" => "placement-groups",
        "security_group" => "security-groups",
        "private_nic" => "private-network-interfaces",
        "rule" => "rules",
        "volume" => "volumes",
        "snapshot" => "snapshots",
        "ip" => return ip(s, item),
        "image" => "images",
        _ => return Err(ContractError::Route),
    };
    resources::identity(s, item, label)?;
    match kind {
        "private_nic" => {
            network::nic(item)?;
            return matches_path(s, item, "server_id", "server_id");
        }
        "rule" => return network::rule(item),
        "image" => {
            if let Some(Part::Bool(expected)) = s.query("public")
                && item.required("public")?.boolean()? != *expected
            {
                return Err(ContractError::Scope);
            }
            if s.account() == AccountScope::Unscoped && !item.required("public")?.boolean()? {
                return Err(ContractError::Scope);
            }
        }
        _ => {}
    }
    resources::v1_owner(s, item)?;
    match kind {
        "security_group" => check_array(item, "servers", |value| {
            value.required("id")?.with_text(id)?
        }),
        "server" => server(s, item),
        "volume" | "snapshot" => disk(s, item),
        "image" => image(item),
        _ => Ok(()),
    }
}

fn disk(s: Subject<'_>, item: &Value) -> Result<()> {
    resources::size(item)?;
    if let Some(server) = optional(item, "server")? {
        server.required("id")?.with_text(id)??;
    }
    if let Some(base) = optional(item, "base_volume")? {
        let volume_id = base.required("id")?;
        volume_id.with_text(id)??;
        matches_filter(s, volume_id, "base_volume_id")?;
    } else if s.query("base_volume_id").is_some() {
        return Err(ContractError::Scope);
    }
    if let Some(typ) = s.query("volume_type") {
        echo(item.required("volume_type")?, typ)?;
    }
    Ok(())
}

pub(super) fn ip(s: Subject<'_>, item: &Value) -> Result<()> {
    resources::identity(s, item, "ips")?;
    resources::v1_owner(s, item)?;
    let address = network::ip(item, false)?;
    if let Some(selector) = s.path("ip") {
        match selector.text()?.parse::<IpAddr>() {
            Ok(ip) if ip != address => return Err(ContractError::Scope),
            Ok(_) => {}
            Err(_) => echo(item.required("id")?, selector)?,
        }
    }
    if let Some(typ) = s.query("type") {
        echo(item.required("type")?, typ)?;
    }
    let attached = optional(item, "server")?;
    if let Some(server) = attached {
        server.required("id")?.with_text(id)??;
    }
    if let Some(filter) = s.query("server") {
        echo(
            attached.ok_or(ContractError::Scope)?.required("id")?,
            filter,
        )?;
    }
    if let Some(Part::Bool(detached)) = s.query("detached")
        && *detached == attached.is_some()
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn image(item: &Value) -> Result<()> {
    if let Some(root) = optional(item, "root_volume")? {
        root.required("id")?.with_text(id)??;
        if root.get("size")?.is_some() {
            resources::size(root)?;
        }
    }
    if let Some(extra) = optional(item, "extra_volumes")? {
        output::visit(extra, |slot, volume| {
            crate::wire::scalar::parse_u32(slot)?;
            volume.required("id")?.with_text(id)??;
            resources::size(volume)
        })?;
    }
    Ok(())
}

fn server(s: Subject<'_>, item: &Value) -> Result<()> {
    let server_id = item.required("id")?;
    matches_filter(s, server_id, "servers")?;
    check_text(item, &["mac_address"], network::mac)?;
    check_text(item, &["admin_password_encryption_ssh_key_id"], id)?;
    if let Some(address) = optional(item, "private_ip")? {
        address.with_text(|v| v.parse::<IpAddr>().map_err(|_| ContractError::Value))??;
    }
    for (field, v6) in [("public_ip", false), ("ipv6", true)] {
        if let Some(ip) = optional(item, field)? {
            network::ip(ip, v6)?;
        }
    }
    check_array(item, "public_ips", |v| network::ip(v, false).map(|_| ()))?;
    check_array(item, "private_nics", |nic| {
        resources::identity(s, nic, "private-network-interfaces")?;
        network::nic(nic)?;
        server_id.with_text(|id| equal(nic.required("server_id")?, id))?
    })?;
    if let Some(volumes) = optional(item, "volumes")? {
        output::visit(volumes, |slot, disk| {
            crate::wire::scalar::parse_u32(slot)?;
            disk.required("id")?.with_text(id)??;
            if optional(disk, "size")?.is_some() {
                resources::size(disk)?;
            }
            if let Some(project_id) = optional(disk, "project")? {
                item.required("project")?
                    .with_text(|expected| equal(project_id, expected))??;
            }
            if let Some(org) = optional(disk, "organization")? {
                item.required("organization")?
                    .with_text(|expected| equal(org, expected))??;
            }
            if disk.get("zone")?.is_some() {
                resources::zone(s, disk)?;
            }
            if let Some(attached) = optional(disk, "server")? {
                server_id.with_text(|id| equal(attached.required("id")?, id))??;
            }
            Ok(())
        })?;
    }
    Ok(())
}
