use super::*;
use Action::*;

fn check(s: Subject<'_>, r: Review<'_>, device: &View<'_, m::Device>) -> Result<()> {
    observed(device.get(m::Device::ID)?, required(s, "device_id")?)?;
    observed(device.get(m::Device::HUB_ID)?, r.parent()?)?;
    if let Presence::Value(region) = device.get(m::Device::REGION)? {
        same(region.inspect(|v| v == Region::FrPar.as_str())?)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    match s.get("description") {
        Some(Part::Text("")) => {}
        Some(Part::Text(v)) => label(v, 4096)?,
        _ => {}
    }
    match (op, r.action) {
        ("ListDevices", InspectHub) => {}
        ("GetDevice", InspectDevice(key)) => bind(s, "device_id", key.as_str())?,
        ("GetDeviceCertificate", InspectDevice(key)) => {
            bind(s, "device_id", key.as_str())?;
            return Ok(Credentials::InspectDevice);
        }
        ("CreateDevice", CreateDevice { hub, name, policy }) => {
            hubs::available(s, hub, r.parent()?)?;
            bind(s, "name", name)?;
            filters::permissions(s, None, policy)?;
            return Ok(Credentials::IssueDevice);
        }
        (
            "UpdateDevice",
            ChangeDevice {
                before,
                policy,
                move_to,
            },
        ) => {
            check(s, r, before)?;
            match (text(s, "hub_id")?, move_to) {
                (Some(new), Some((hub, _cost))) if new != r.parent()? => {
                    hubs::available(s, hub, new)?
                }
                (None, None) => {}
                _ => return Err(ContractError::Intent),
            }
            filters::permissions(s, Some(before), policy)?;
        }
        ("EnableDevice", Activate(before, policy)) => {
            check(s, r, before)?;
            observed(before.get(m::Device::STATUS)?, "disabled")?;
            filters::permissions(s, Some(before), policy)?;
        }
        ("DisableDevice", Deactivate(before)) => {
            check(s, r, before)?;
            observed(before.get(m::Device::STATUS)?, "enabled")?;
        }
        ("DeleteDevice", DestroyDevice(before)) => check(s, r, before)?,
        ("RenewDeviceCertificate", RenewDevice(before)) => {
            check(s, r, before)?;
            return Ok(Credentials::RotateDevice);
        }
        ("SetDeviceCertificate", PinDevice(before, pem)) => {
            check(s, r, before)?;
            bind(s, "certificate_pem", pem)?;
            credentials::certificate(pem)?;
            return Ok(Credentials::PinDevice);
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(Credentials::None)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value, r: Review<'_>) -> Result<()> {
    match op {
        "ListDevices" => page(data, "devices", "id", 100, |v| device(s, v, r)),
        "CreateDevice" | "RenewDeviceCertificate" => {
            device(s, data.required("device")?, r)?;
            credentials::issued(data.required("certificate")?)
        }
        "GetDeviceCertificate" | "SetDeviceCertificate" => {
            device(s, data.required("device")?, r)?;
            let pem = data.required("certificate_pem")?;
            credentials::public(pem)?;
            if let PinDevice(_, expected) = r.action {
                equal(pem, expected)?;
            }
            Ok(())
        }
        "GetDevice" | "UpdateDevice" | "EnableDevice" | "DisableDevice" => device(s, data, r),
        _ => Err(ContractError::Route),
    }
}

fn device(s: Subject<'_>, v: &Value, r: Review<'_>) -> Result<()> {
    let parent = text(s, "hub_id")?.unwrap_or(r.parent()?);
    resource(s, v, "devices", "device_id", Some(parent))?;
    let status = v.required("status")?;
    status.with_text(|v| label(v, 64))??;
    if status.with_text(|v| v == "disabled")? && v.required("is_connected")?.boolean()? {
        return Err(ContractError::Combination);
    }
    if let Some(value) = s.query("status") {
        echo(status, value)?;
    }
    let insecure = v.required("allow_insecure")?.boolean()?;
    if let Some(expected) = flag(s, "allow_insecure")? {
        same(expected == insecure)?;
    }
    let multiple = v.required("allow_multiple_connections")?.boolean()?;
    let custom = v.required("has_custom_certificate")?.boolean()?;
    if let Some(value) = v.get("description")? {
        value.with_text(|text| {
            if text.is_empty() {
                Ok(())
            } else {
                label(text, 4096)
            }
        })??;
    }
    match s.get("description") {
        Some(Part::Text(expected)) => equal(v.required("description")?, expected)?,
        Some(Part::Null) => {
            if let Some(item) = v.get("description")? {
                equal(item, "")?;
            }
        }
        _ => {}
    }
    filters::check(v.required("message_filters")?)?;
    match r.action {
        CreateDevice { policy, .. } | ChangeDevice { policy, .. } | Activate(_, policy) => {
            same(policy.allow_insecure == insecure && policy.multiple == multiple)?;
            filters::compare(&View::new(v)?, policy)?;
        }
        _ => {}
    }
    match r.action {
        Activate(..) => equal(status, "enabled")?,
        Deactivate(_) => equal(status, "disabled")?,
        PinDevice(..) => same(custom)?,
        RenewDevice(_) | CreateDevice { .. } => same(!custom)?,
        _ => {}
    }
    if let Activate(old, _)
    | Deactivate(old)
    | ChangeDevice { before: old, .. }
    | PinDevice(old, _)
    | RenewDevice(old) = r.action
    {
        old.get(m::Device::NAME)?
            .required()?
            .inspect(|name| equal(v.required("name")?, name))??;
        if !matches!(r.action, Activate(..) | Deactivate(_))
            && status.with_text(|v| v == "enabled")?
        {
            observed(old.get(m::Device::STATUS)?, "enabled")?;
        }
        if !matches!(r.action, PinDevice(..) | RenewDevice(_)) {
            same(custom == old.get(m::Device::HAS_CUSTOM_CERTIFICATE)?.required()?)?;
        }
        if !matches!(r.action, ChangeDevice { .. } | Activate(..)) {
            same(insecure == old.get(m::Device::ALLOW_INSECURE)?.required()?)?;
            same(multiple == old.get(m::Device::ALLOW_MULTIPLE_CONNECTIONS)?.required()?)?;
            filters::unchanged(old, &View::new(v)?)?;
        }
    }
    Ok(())
}
