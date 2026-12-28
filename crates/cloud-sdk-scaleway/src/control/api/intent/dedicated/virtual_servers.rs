use super::virtual_server::*;
use super::*;
use crate::identity::Srn;

pub(super) fn read(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    let kind = match key {
        GetServer::ID => {
            bind(s, data, "id", "server_id")?;
            return server(s, data);
        }
        GetOffer::ID => {
            bind(s, data, "id", "offer_id")?;
            return offer(data);
        }
        ListOffers::ID => "offers",
        ListServers::ID => "servers",
        ListOS::ID => "os",
        ListLocations::ID => "locations",
        _ => return Err(ContractError::Route),
    };
    let items = array(data, kind, 100)?;
    for (i, item) in items.iter().enumerate() {
        match kind {
            "servers" => server(s, item)?,
            "offers" => offer(item)?,
            "os" => {
                identity(item, kind)?;
                needed(item, "name")?;
            }
            "locations" => {
                identity(item, kind)?;
                for offer in children(item, "available_offer_ids", 256)? {
                    offer.with_text(opaque)??;
                }
            }
            _ => return Err(ContractError::Route),
        }
        item.required("id")?.with_text(|id| {
            for prior in items.iter().take(i) {
                if prior.required("id")?.with_text(|s| s == id)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

fn identity(data: &Value, kind: &str) -> Result<()> {
    let key = data.required("id")?;
    key.with_text(opaque)??;
    if let Some(value) = optional(data, "srn")? {
        value.with_text(|v| {
            let resource = Srn::parse(v).map_err(|_| ContractError::Value)?;
            if resource.product() != "vps"
                || resource.locality() != Locality::Global
                || resource.resource_type() != kind
            {
                return Err(ContractError::Scope);
            }
            equal(key, resource.resource_id())
        })??;
    }
    Ok(())
}

fn offer(item: &Value) -> Result<()> {
    identity(item, "offers")?;
    needed(item, "name")?;
    if let Some(spec) = optional(item, "hardware_specs")? {
        for name in ["core_count", "storage_bytes", "ram_bytes"] {
            if validation::signed(spec.required(name)?)? <= 0 {
                return Err(ContractError::Value);
            }
        }
    }
    if let Some(spec) = optional(item, "network_specs")? {
        for name in ["bandwidth_max", "bandwidth_speed_gbps"] {
            if let Some(value) = optional(spec, name)?
                && validation::signed(value)? < 0
            {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn server(s: Subject<'_>, item: &Value) -> Result<()> {
    identity(item, "servers")?;
    owned(s, item)?;
    needed(item, "status")?;
    for field in ["offer_id", "location_id", "os_id"] {
        if let Some(value) = optional(item, field)? {
            value.with_text(opaque)??;
        }
    }
    for value in children(item, "ips", 128)? {
        ip(value)?;
    }
    Ok(())
}
