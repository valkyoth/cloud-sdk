use super::*;
use cloud_sdk_sanitization::SecretBuffer;

type Window = (Option<Timestamp>, Option<Timestamp>);

pub(super) fn window(s: Subject<'_>) -> Result<Window> {
    let time = |key| -> Result<Option<Timestamp>> {
        s.query(key)
            .map(|p| Ok(Timestamp::parse(p.text()?)?))
            .transpose()
    };
    let start = time("start_at")?;
    let end = time("end_at")?;
    if let (Some(a), Some(b)) = (start, end)
        && a >= b
    {
        return Err(ContractError::Combination);
    }
    Ok((start, end))
}

pub(super) fn metrics(s: Subject<'_>, data: &Value) -> Result<()> {
    let (start, end) = window(s)?;
    let series = data.required("timeseries")?.array()?;
    if series.len() > 256 {
        return Err(ContractError::Limit);
    }
    let mut budget = 16_384usize;
    for item in series {
        let name = item.required("name")?;
        name.with_text(label)??;
        if let Some(metric) = s.query("metric_name") {
            echo(name, metric)?;
        }
        if let Some(meta) = item.get("metadata")? {
            let mut keys = 64usize;
            output::visit(meta, |key, value| {
                keys = keys.checked_sub(1).ok_or(ContractError::Limit)?;
                label(key)?;
                if value.with_text(str::len)? > 4096 {
                    return Err(ContractError::Limit);
                }
                Ok(())
            })?;
            check_account(s.account(), meta)?;
            if let Some(cluster) = meta.get("cluster_id")? {
                equal(cluster, text(s, "cluster_id")?)?;
            }
            if let Some(loc) = meta.get("zone")? {
                equal(loc, zone(s)?.as_str())?;
            }
        }
        let points = item.required("points")?.array()?;
        budget = budget
            .checked_sub(points.len())
            .ok_or(ContractError::Limit)?;
        let mut previous = None;
        for value in points {
            let instant = Measurement::read(value)?.timestamp();
            if previous.is_some_and(|t| t >= instant)
                || start.is_some_and(|t| t > instant)
                || end.is_some_and(|t| t < instant)
            {
                return Err(ContractError::Combination);
            }
            previous = Some(instant);
        }
    }
    Ok(())
}

pub(super) fn certificate(data: &Value, evidence: &RedisReview<'_>) -> Result<()> {
    let expected = evidence.current()?.get(Cluster::NAME)?.required()?;
    data.required("name")?.with_text(|name| {
        label(name)?;
        if name.contains(['/', '\\', ':']) || matches!(name, "." | "..") {
            return Err(ContractError::Value);
        }
        if let Some(cluster) = name
            .strip_prefix("SSL_redis-")
            .and_then(|v| v.strip_suffix(".pem"))
        {
            same(expected, cluster)?;
        }
        Ok(())
    })??;
    let allowed = data.required("content_type")?.with_text(|mime| {
        mime.len() <= 256
            && !mime.contains(char::is_control)
            && matches!(
                mime.split(';').next().map(str::trim_ascii),
                Some(
                    "application/x-pem-file"
                        | "application/pem-certificate-chain"
                        | "application/x-x509-ca-cert"
                        | "application/octet-stream"
                        | "text/plain"
                )
            )
    })?;
    if !allowed {
        return Err(ContractError::Value);
    }
    data.required("content")?.with_text(|encoded| {
        if encoded.len() > 131_072 {
            return Err(ContractError::Limit);
        }
        let mut bytes = alloc::vec::Vec::new();
        bytes
            .try_reserve_exact(encoded.len())
            .map_err(|_| ContractError::Allocation)?;
        bytes.extend_from_slice(encoded.as_bytes());
        let mut protected = SecretBuffer::new(&mut bytes);
        let decoded = base64_ng::STANDARD
            .decode_in_place(protected.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        pem(core::str::from_utf8(decoded).map_err(|_| ContractError::Value)?)
    })?
}

// File is a JSON base64 envelope. Check only certificate PEM framing and
// encoding here; this is neither X.509 validation nor a new trust anchor.
fn pem(mut text: &str) -> Result<()> {
    for _ in 0..8 {
        let (body, next) = text
            .strip_prefix("-----BEGIN CERTIFICATE-----")
            .and_then(|v| v.split_once("-----END CERTIFICATE-----"))
            .ok_or(ContractError::Value)?;
        if !(body.starts_with('\n') || body.starts_with("\r\n"))
            || !body.ends_with('\n')
            || body.len() > 32768
        {
            return Err(ContractError::Value);
        }
        let mut bytes = alloc::vec::Vec::new();
        bytes
            .try_reserve_exact(body.len())
            .map_err(|_| ContractError::Allocation)?;
        bytes.extend(body.bytes().filter(|b| !matches!(b, b'\r' | b'\n')));
        let mut protected = SecretBuffer::new(&mut bytes);
        let der = base64_ng::STANDARD
            .decode_in_place(protected.as_mut_slice())
            .map_err(|_| ContractError::Value)?;
        if der.len() < 64 || der.len() > 16384 || der.first() != Some(&0x30) {
            return Err(ContractError::Value);
        }
        if next.is_empty() {
            return Ok(());
        }
        text = next
            .strip_prefix("\r\n")
            .or_else(|| next.strip_prefix('\n'))
            .ok_or(ContractError::Value)?;
        if text.is_empty() {
            return Ok(());
        }
    }
    Err(ContractError::Limit)
}
