//! Catalog observations cannot supply execution authority or a price quote.
use super::*;
use crate::control::qaas::v1alpha1::api::{Application, Platform};

fn filter(s: Subject<'_>, v: &Value, key: &str, field: &str) -> Result<()> {
    if let Some(expected) = s.query(key) {
        echo(v.required(field)?, expected)?
    }
    Ok(())
}

pub(super) fn ids(items: &[Value]) -> Result<()> {
    bound(items.len(), 256)?;
    for (i, item) in items.iter().enumerate() {
        checked(item, uuid)?;
        unique(previous(items, i)?, item, None)?;
    }
    Ok(())
}

pub(super) fn application(s: Subject<'_>, v: &Value) -> Result<()> {
    identifier(s, v, "applications", "application_id")?;
    checked(v.required("name")?, label)?;
    checked(v.required("type")?, label)?;
    filter(s, v, "name", "name")?;
    filter(s, v, "application_type", "type")?;
    if let Some(ids_list) = v.get("compatible_platform_ids")? {
        ids(ids_list.array()?)?
    }
    if let Some(input) = v.get("input_template")? {
        bound(input.with_text(str::len)?, OPTIONS)?
    }
    Ok(())
}

fn booking(v: &Value) -> Result<()> {
    for (a, b) in [
        ("min_duration", "max_duration"),
        ("min_planification_duration", "max_planification_duration"),
    ] {
        let min = timing::observed(v, a)?;
        let max = timing::observed(v, b)?;
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            return Err(ContractError::Combination);
        }
    }
    timing::observed(v, "max_cancellation_duration")?;
    Ok(())
}

fn prices(v: &Value) -> Result<()> {
    let mut currency = None;
    for key in ["price_per_hour", "price_per_shot", "price_per_circuit"] {
        if let Some(amount) = v.get(key)? {
            let code = amount.required("currency_code")?;
            if let Some(earlier) = currency
                && !same(earlier, code)?
            {
                return Err(ContractError::Combination);
            }
            currency = Some(code);
            if validation::signed(amount.required("units")?)? < 0
                || validation::signed(amount.required("nanos")?)? < 0
            {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn platform(s: Subject<'_>, v: &Value) -> Result<()> {
    identifier(s, v, "platforms", "platform_id")?;
    for field in [
        "name",
        "type",
        "technology",
        "availability",
        "provider_name",
        "backend_name",
    ] {
        checked(v.required(field)?, label)?;
    }
    for (key, field) in [
        ("platform_type", "type"),
        ("platform_technology", "technology"),
        ("name", "name"),
        ("provider_name", "provider_name"),
        ("backend_name", "backend_name"),
    ] {
        filter(s, v, key, field)?;
    }
    if let Some(info) = v.get("booking_requirement")? {
        booking(info)?
    }
    if let Some(value) = v.get("documentation_url")?
        && !value.with_text(str::is_empty)?
    {
        checked(value, url)?
    }
    for (key, max) in [
        ("description", 4096),
        ("version", 255),
        ("metadata", OPTIONS),
    ] {
        if let Some(value) = v.get(key)? {
            bound(value.with_text(str::len)?, max)?
        }
    }
    if let Some(hardware) = v.get("hardware")? {
        for key in ["name", "gpus_network"] {
            if let Some(value) = hardware.get(key)? {
                bound(value.with_text(str::len)?, 255)?
            }
        }
    }
    prices(v)
}

impl View<'_, Platform> {
    /// Read all three limits for the independently selected available
    /// platform. This neither guarantees availability nor estimates cost.
    pub fn qaas_limits(&self, id: ResourceId<'_>) -> Result<QaasDimensions> {
        if !self
            .get(Platform::ID)?
            .required()?
            .inspect(|s| s == id.as_str())?
        {
            return Err(ContractError::Scope);
        }
        consent(
            self.get(Platform::AVAILABILITY)?
                .required()?
                .inspect(|v| v == "available")?,
        )?;
        let limits = QaasDimensions {
            qubits: self.get(Platform::MAX_QUBIT_COUNT)?.required()?,
            shots: self.get(Platform::MAX_SHOT_COUNT)?.required()?,
            circuits: self.get(Platform::MAX_CIRCUIT_COUNT)?.required()?,
        };
        limits.check(limits)?;
        Ok(limits)
    }
}

impl View<'_, Application> {
    /// Compare a previously selected application/platform pair with the
    /// checked catalog reply. No application is selected from the response.
    pub fn qaas_compatibility<'a>(
        &self,
        application: ResourceId<'a>,
        platform: ResourceId<'a>,
    ) -> Result<QaasEvidence<'a>> {
        if !self
            .get(Application::ID)?
            .required()?
            .inspect(|id| id == application.as_str())?
        {
            return Err(ContractError::Scope);
        }
        for item in self
            .get(Application::COMPATIBLE_PLATFORM_IDS)?
            .required()?
            .iter()
        {
            if item?.inspect(|id| id == platform.as_str())? {
                return Ok(QaasEvidence::Compatibility {
                    application,
                    platform,
                });
            }
        }
        Err(ContractError::Scope)
    }
}
