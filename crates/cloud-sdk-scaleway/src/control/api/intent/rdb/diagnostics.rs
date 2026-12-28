//! Diagnostics are JSON observations. Only the certificate carries bytes.
use super::*;
use crate::endpoint::ReturnedUrl;

pub(super) fn chronology(item: &Value, before: &str, after: &str) -> Result<()> {
    if let (Some(a), Some(b)) = (present(item, before)?, present(item, after)?)
        && a.with_text(Timestamp::parse)?? > b.with_text(Timestamp::parse)??
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn url(text: &str) -> Result<()> {
    ReturnedUrl::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn download(s: Subject<'_>, v: &Value, expiration: &str) -> Result<()> {
    if let Some(value) = present(v, "download_url")? {
        // UpdateDatabaseBackup has a non-sensitive ledger entry but the
        // response model also permits the same optional bearer URL.
        if !s.intent.sensitive {
            return Err(ContractError::Intent);
        }
        checked(value, url)?;
    }
    chronology(v, "created_at", expiration)
}

fn artifact(s: Subject<'_>, item: &Value, path: &str) -> Result<()> {
    resources::identity(s, item, path)?;
    let parent = item.required("instance_id")?;
    checked(parent, uuid)?;
    if let Some(instance) = s.query("instance_id") {
        echo(parent, instance)?;
    }
    checked(item.required("name")?, label)?;
    checked(item.required("status")?, label)?;
    if let Some(size) = present(item, "size")? {
        validation::unsigned(size)?;
    }
    chronology(item, "created_at", "updated_at")?;
    chronology(item, "created_at", "expires_at")
}

pub(super) fn backup(s: Subject<'_>, item: &Value) -> Result<()> {
    artifact(s, item, "database_backup_id")?;
    checked(item.required("database_name")?, label)?;
    download(s, item, "download_url_expires_at")
}

pub(super) fn snapshot(s: Subject<'_>, item: &Value) -> Result<()> {
    artifact(s, item, "snapshot_id")?;
    if let Some(volume) = item.get("volume_type")? {
        checked(volume.required("type")?, label)?;
    }
    Ok(())
}

pub(super) fn log(s: Subject<'_>, item: &Value) -> Result<()> {
    resources::identity(s, item, "instance_log_id")?;
    checked(item.required("status")?, label)?;
    checked(item.required("node_name")?, label)?;
    download(s, item, "expires_at")
}

pub(super) fn filename(name: &str) -> Result<()> {
    label(name)?;
    if matches!(name, "." | "..") || name.contains(['/', '\\', ':']) || name.trim() != name {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn detail(item: &Value) -> Result<()> {
    checked(item.required("log_name")?, filename)?;
    validation::unsigned(item.required("size")?)?;
    Ok(())
}

pub(super) fn certificate(data: &Value) -> Result<()> {
    checked(data.required("name")?, filename)?;
    if !data.required("content_type")?.with_text(|mime| {
        matches!(
            mime,
            "text/plain"
                | "text/plain; charset=utf-8"
                | "application/octet-stream"
                | "application/pkix-cert"
                | "application/x-x509-ca-cert"
                | "application/x-pem-file"
                | "application/pem-certificate-chain"
        )
    })? {
        return Err(ContractError::Value);
    }
    // Shared Base64 validation has already verified the alphabet and padding.
    let bytes = data.required("content")?.with_text(str::len)?;
    if bytes == 0 {
        return Err(ContractError::Missing);
    }
    limit(bytes, 262_144)
}

pub(super) fn metrics(s: Subject<'_>, data: &Value) -> Result<()> {
    let (from, to) = window(s)?;
    let series = data.required("timeseries")?.array()?;
    limit(series.len(), 256)?;
    let mut remaining = 8192usize;
    for line in series {
        let name = line.required("name")?;
        checked(name, label)?;
        if let Some(filter) = s.query("metric_name") {
            echo(name, filter)?;
        }
        if let Some(metadata) = line.get("metadata")? {
            let mut keys = 64usize;
            output::visit(metadata, |key, value| {
                keys = keys.checked_sub(1).ok_or(ContractError::Limit)?;
                label(key)?;
                limit(value.with_text(str::len)?, 1024)
            })?;
        }
        let points = line.required("points")?.array()?;
        remaining = remaining
            .checked_sub(points.len())
            .ok_or(ContractError::Limit)?;
        let mut previous = None;
        let mut direction = None;
        for point in points {
            let time = Measurement::read(point)?.timestamp();
            if from.is_some_and(|start| time < start) || to.is_some_and(|end| time > end) {
                return Err(ContractError::Scope);
            }
            if let Some(old) = previous {
                let order = time.cmp(&old);
                if order.is_eq() || direction.is_some_and(|d| d != order) {
                    return Err(ContractError::Value);
                }
                direction = Some(order);
            }
            previous = Some(time);
        }
    }
    Ok(())
}
