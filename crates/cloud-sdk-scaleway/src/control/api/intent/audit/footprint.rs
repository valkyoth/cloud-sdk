use super::*;
use crate::control::environmental_footprint::v1alpha1::user::{DownloadImpactReport, File};
use cloud_sdk_sanitization::SecretBuffer;

pub(super) fn filter(s: Subject<'_>, inclusive: bool) -> Result<()> {
    range(s, "start_date", "end_date", 10 * 366 * 86_400, inclusive)?;
    for key in [
        "project_ids",
        "regions",
        "zones",
        "service_categories",
        "product_categories",
    ] {
        if let Some(Part::Array(items)) = s.get(key) {
            valid(!items.is_empty())?;
            for item in items {
                let value = item.text()?;
                match key {
                    "project_ids" => id(value)?,
                    "regions" => valid(Region::parse(value).is_ok())?,
                    "zones" => {
                        let zone = Zone::parse(value).map_err(|_| ContractError::Value)?;
                        selected(s, "regions", zone.region().as_str())?;
                    }
                    _ => valid(!value.starts_with("unknown_"))?,
                }
            }
        }
    }
    Ok(())
}

fn selected(s: Subject<'_>, k: &str, value: &str) -> Result<()> {
    if let Some(Part::Array(allowed)) = s.get(k) {
        in_scope(allowed.iter().any(|a| a.text() == Ok(value)))?;
    }
    Ok(())
}

fn amount(v: &Value, key: &str) -> Result<()> {
    let impact = v.required(key)?;
    for unit in ["kg_co2_equivalent", "m3_water_usage"] {
        // Original base-10 lexeme remains available through Observed::inspect.
        valid(
            impact
                .required(unit)?
                .with_number(|n| !n.starts_with('-'))?,
        )?;
    }
    Ok(())
}

fn skus(s: Subject<'_>, v: &Value) -> Result<()> {
    if let Some(values) = present(v, "skus")? {
        let items = values.array()?;
        count(items.len(), 1024)?;
        for item in items {
            item.required("sku")?.with_text(|x| bounded(x, 256))??;
            for (name, key) in [
                ("product_category", "product_categories"),
                ("service_category", "service_categories"),
            ] {
                if s.get(key).is_some() {
                    item.required(name)?.with_text(|v| selected(s, key, v))??;
                }
            }
            amount(item, "total_sku_impact")?;
        }
    }
    Ok(())
}

fn area(s: Subject<'_>, v: &Value) -> Result<()> {
    let reg = v.required("region")?.with_text(|value| {
        selected(s, "regions", value)?;
        Region::parse(value).map_err(|_| ContractError::Value)
    })??;
    amount(v, "total_region_impact")?;
    skus(s, v)?;
    if let Some(values) = present(v, "zones")? {
        let zones = values.array()?;
        unique(zones, "zone")?;
        for entry in zones {
            entry.required("zone")?.with_text(|value| {
                selected(s, "zones", value)?;
                in_scope(Zone::parse(value).is_ok_and(|zone| zone.region() == reg))
            })??;
            amount(entry, "total_zone_impact")?;
            skus(s, entry)?;
        }
    }
    Ok(())
}

pub(super) fn data(s: Subject<'_>, v: &Value) -> Result<()> {
    let mut lower = None;
    for key in ["start_date", "end_date"] {
        let time = v.required(key)?.with_text(stamp)??;
        if let Some(input) = optional(s, key)? {
            in_scope(stamp(input)? == time)?;
        }
        if let Some(start) = lower {
            valid(start < time)?;
        }
        lower = Some(time);
    }
    amount(v, "total_impact")?;
    let projects = collection(v, "projects", 256)?;
    unique(projects, "project_id")?;
    for project in projects {
        project.required("project_id")?.with_text(|p| {
            id(p)?;
            selected(s, "project_ids", p)
        })??;
        amount(project, "total_project_impact")?;
        let regions = collection(project, "regions", 16)?;
        unique(regions, "region")?;
        for entry in regions {
            area(s, entry)?;
        }
    }
    Ok(())
}

pub(super) fn availability(s: Subject<'_>, v: &Value) -> Result<()> {
    let start = optional(s, "start_date")?.map(stamp).transpose()?;
    let end = optional(s, "end_date")?.map(stamp).transpose()?;
    for key in ["month_summary_reports", "yearly_summary_reports"] {
        let values = collection(v, key, 256)?;
        for (i, date) in values.iter().enumerate() {
            let time = date.with_text(stamp)??;
            in_scope(start.is_none_or(|t| t <= time) && end.is_none_or(|t| time <= t))?;
            for earlier in values.iter().take(i) {
                if earlier.with_text(stamp)?? == time {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn report(v: &Value) -> Result<()> {
    if let Some(name) = present(v, "name")? {
        name.with_text(|name| bounded(name, 512))??;
    }
    equal(v.required("content_type")?, "application/pdf")?;
    v.required("content")?.with_text(|text| {
        let n = base64_ng::ct::STANDARD
            .decoded_len(text.as_bytes())
            .map_err(|_| ContractError::Value)?;
        count(n, 1024 * 1024)?;
        // Two base64 quanta suffice to check the PDF signature.
        let mut bytes = [0u8; 6];
        let mut prefix = SecretBuffer::new(&mut bytes);
        let chunk = text.as_bytes().get(..8).ok_or(ContractError::Value)?;
        base64_ng::ct::STANDARD
            .decode_slice_clear_tail(chunk, prefix.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        valid(prefix.as_slice().starts_with(b"%PDF-"))
    })?
}

impl ControlResponse<DownloadImpactReport> {
    /// Decode the untrusted PDF for a scoped callback. Scratch is cleared on
    /// return or unwind. Neither the file name nor the contents authorize I/O.
    /// The prefix check does not sanitize PDF objects or embedded scripts.
    pub fn with_impact_pdf<R>(
        &self,
        scratch: &mut [u8],
        read: impl FnOnce(&[u8]) -> R,
    ) -> Result<R> {
        let mut guard = SecretBuffer::new(scratch);
        self.data()?
            .get(File::CONTENT)?
            .required()?
            .inspect(|value| {
                let n = base64_ng::ct::STANDARD
                    .decode_slice_clear_tail(value.as_bytes(), guard.as_mut_slice())
                    .map_err(|_| ContractError::Limit)?;
                Ok(read(guard.as_slice().get(..n).ok_or(ContractError::Limit)?))
            })?
    }
}
