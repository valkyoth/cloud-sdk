use super::*;
use apple_silicon::v1alpha1::api::{OS, OSSupportedServerType, ServerType};

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetServerType" => {
            equal(data.required("name")?, text(s, "server_type")?)?;
            offer(s, data, false)
        }
        "ListServerTypes" => {
            let entries = data.required("server_types")?.array()?;
            unique(entries, Some("name"), 512)?;
            for item in entries {
                offer(s, item, true)?;
            }
            Ok(())
        }
        "GetOS" => {
            equal(data.required("id")?, text(s, "os_id")?)?;
            image(s, data, true)
        }
        "ListOS" => {
            let entries = data.required("os")?.array()?;
            unique(entries, Some("id"), 100)?;
            for item in entries {
                listed_image(s, item)?;
                if let Some(typ) = s.query("server_type") {
                    supports(&View::new(item)?, typ.text()?)?;
                }
                if let Some(filter) = s.query("name").map(Part::text).transpose()?
                    && !item.required("name")?.with_text(|n| n.contains(filter))?
                {
                    return Err(ContractError::Scope);
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn positive(v: &Value) -> Result<u64> {
    let n = validation::unsigned(v)?;
    if n == 0 {
        return Err(ContractError::Value);
    }
    Ok(n)
}

// The list routes are bound to fr-par-3. An optional zone echo may be
// omitted or empty; neither is evidence for a lease or installation.
fn listed_zone(s: Subject<'_>, item: &Value) -> Result<()> {
    let expected = zone(s)?.as_str();
    if let Some(echo) = item.get("zone")?
        && !echo.with_text(|z| z.is_empty() || z == expected)?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn listed_image(s: Subject<'_>, item: &Value) -> Result<()> {
    item.required("id")?.with_text(id)??;
    listed_zone(s, item)?;
    image_fields(item)
}

fn offer(s: Subject<'_>, v: &Value, listed: bool) -> Result<()> {
    if listed {
        listed_zone(s, v)?;
    } else {
        equal(v.required("zone")?, zone(s)?.as_str())?;
    }
    let name = v.required("name")?;
    name.with_text(sku)??;
    if let Some(term) = optional(v, "minimum_lease_duration")? {
        // The CLI's ListServerTypes cassette reports exactly 0s for Asahi.
        // This is discovery metadata, never a shorter lease approval.
        let asahi_zero =
            listed && term.with_text(|s| s == "0s")? && name.with_text(|s| s == "M2-L-ASAHI")?;
        if !asahi_zero && term.with_text(Duration::parse)?? <= Duration::new(0, 0)? {
            return Err(ContractError::Value);
        }
    }
    if let Some(os) = v.get("default_os")? {
        if listed {
            listed_image(s, os)?;
        } else {
            image(s, os, false)?;
        }
        if let Some(types) = os.get("supported_server_types")? {
            let image = View::new(os)?;
            // CLI v2.69.0 lists default images with an empty support array
            // but an exact SKU in the legacy compatibility array.
            if listed && types.array()?.is_empty() {
                name.with_text(|typ| compatible(&image, typ))??;
            } else {
                name.with_text(|typ| supports(&image, typ))??;
            }
        }
    }
    for field in ["memory", "disk"] {
        if let Some(item) = v.get(field)? {
            positive(item.required("capacity")?)?;
        }
    }
    if let Some(cpu) = v.get("cpu")? {
        for field in ["core_count", "frequency", "sockets", "threads_per_core"] {
            if let Some(n) = cpu.get(field)? {
                positive(n)?;
            }
        }
    }
    if let Some(network) = v.get("network")? {
        let default = network
            .get("default_public_bandwidth")?
            .map(positive)
            .transpose()?;
        if let Some(speeds) = network.get("supported_bandwidth")? {
            let speeds = speeds.array()?;
            if speeds.len() > 128 {
                return Err(ContractError::Limit);
            }
            let mut minimum = None;
            for (i, speed) in speeds.iter().enumerate() {
                let bps = positive(speed)?;
                for prior in speeds.iter().take(i) {
                    if validation::unsigned(prior)? == bps {
                        return Err(ContractError::Duplicate);
                    }
                }
                minimum = Some(minimum.map_or(bps, |n: u64| n.min(bps)));
            }
            if default.is_some() && minimum != default {
                return Err(ContractError::Combination);
            }
        }
    }
    Ok(())
}

pub(super) fn image(s: Subject<'_>, item: &Value, full: bool) -> Result<()> {
    item.required("id")?.with_text(id)??;
    if full || item.get("zone")?.is_some() {
        equal(item.required("zone")?, zone(s)?.as_str())?;
    }
    image_fields(item)
}

fn image_fields(item: &Value) -> Result<()> {
    if let Some(typ) = item.get("name")? {
        typ.with_text(name)??;
    }
    if let Some(types) = item.get("supported_server_types")? {
        let list = types.array()?;
        unique(list, Some("server_type"), 128)?;
        for entry in list {
            entry.required("server_type")?.with_text(sku)??;
        }
    }
    if let Some(types) = item.get("compatible_server_types")? {
        let list = types.array()?;
        unique(list, None, 128)?;
        for entry in list {
            entry.with_text(sku)??;
        }
    }
    Ok(())
}

fn supports(os: &View<'_, OS>, typ: &str) -> Result<()> {
    // Explicit filters and installation evidence still require the new
    // list when present, even if it is empty.
    if let Presence::Value(list) = os.get(OS::SUPPORTED_SERVER_TYPES)? {
        for entry in list.iter() {
            if entry?
                .get(OSSupportedServerType::SERVER_TYPE)?
                .required()?
                .inspect(|s| s == typ)?
            {
                return Ok(());
            }
        }
        return Err(ContractError::Combination);
    }
    compatible(os, typ)
}

fn compatible(os: &View<'_, OS>, typ: &str) -> Result<()> {
    if let Presence::Value(old) = os.get(OS::COMPATIBLE_SERVER_TYPES)? {
        for entry in old.iter() {
            if entry?.inspect(|s| s == typ)? {
                return Ok(());
            }
        }
    }
    Err(ContractError::Combination)
}

/// A matching offer proves the default selection only. An explicit image
/// needs its own observation including the applicable hardware list.
pub(super) fn installation<'a>(
    s: Subject<'_>,
    review: &'a AppleReview<'a>,
    offer: &View<'a, ServerType>,
) -> Result<View<'a, OS>> {
    let image = match (s.get("os_id"), review.image) {
        (None, None) => offer.get(ServerType::DEFAULT_OS)?.required()?,
        (Some(requested), Some(checked)) => {
            let os = checked.data()?;
            same(os.get(OS::ID)?.required()?, requested.text()?)?;
            same(os.get(OS::ZONE)?.required()?, zone(s)?.as_str())?;
            offer
                .get(ServerType::NAME)?
                .required()?
                .inspect(|typ| supports(&os, typ))??;
            os
        }
        _ => return Err(ContractError::Intent),
    };
    if image.get(OS::IS_BETA)?.required()? {
        review.require(Effect::BetaImage)?;
    }
    if matches!(s.get("enable_kext"), Some(Part::Bool(true))) {
        review.require(Effect::KernelExtensions)?;
    }
    Ok(image)
}

pub(super) fn check_install(
    s: Subject<'_>,
    data: &Value,
    review: &AppleReview<'_>,
    offer: &View<'_, ServerType>,
) -> Result<()> {
    let expected = installation(s, review, offer)?;
    let installed = data.required("os")?;
    expected
        .get(OS::ID)?
        .required()?
        .inspect(|image| equal(installed.required("id")?, image))??;
    if let Some(beta) = installed.get("is_beta")?
        && beta.boolean()? != expected.get(OS::IS_BETA)?.required()?
    {
        return Err(ContractError::Scope);
    }
    let enabled = matches!(s.get("enable_kext"), Some(Part::Bool(true)));
    if let Some(observed) = data.get("kext_enabled")? {
        if enabled != observed.boolean()? {
            return Err(ContractError::Scope);
        }
    } else if enabled {
        return Err(ContractError::Missing);
    }
    Ok(())
}
