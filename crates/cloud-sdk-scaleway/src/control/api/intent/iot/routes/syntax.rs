use super::*;
use crate::endpoint::ReturnedUrl;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::net::Ipv4Addr;

fn host(name: &str) -> Result<()> {
    EndpointIdentity::new(EndpointScheme::Https, name, 443, "/")
        .map_err(|_| ContractError::Value)?;
    if let Ok(ip) = name.parse::<Ipv4Addr>() {
        if ip.is_private()
            || ip.is_loopback()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip.is_broadcast()
            || ip.is_multicast()
            || ip.is_documentation()
            || matches!(
                ip.octets(),
                [0 | 224..=255, ..] | [100, 64..=127, ..] | [198, 18..=19, ..] | [192, 0, 0, _]
            )
        {
            return Err(ContractError::Value);
        }
        return Ok(());
    }
    let (_, suffix) = name.rsplit_once('.').ok_or(ContractError::Value)?;
    if matches!(
        suffix,
        "localhost" | "local" | "lan" | "internal" | "home" | "arpa"
    ) || matches!(name, "api.scaleway.com" | "api.scaleway.ai")
        || !suffix.bytes().all(|b| b.is_ascii_lowercase())
        || name.split('.').any(|v| v.starts_with("xn--"))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn rest(verb: &str, uri: &str) -> Result<()> {
    if !matches!(verb, "get" | "post" | "put" | "patch" | "delete") {
        return Err(ContractError::Value);
    }
    ReturnedUrl::new(uri).map_err(|_| ContractError::Value)?;
    let server = uri
        .strip_prefix("https://")
        .and_then(|v| v.split('/').next())
        .ok_or(ContractError::Value)?;
    if server.contains(':')
        || uri.contains(['?', '#', '%', '\\'])
        || uri.split('/').any(|p| matches!(p, "." | ".."))
    {
        return Err(ContractError::Value);
    }
    host(server)
}

pub(super) fn database(
    engine: &str,
    server: &str,
    port: u16,
    db: &str,
    user: &str,
    query: &str,
) -> Result<()> {
    if !matches!(engine, "postgresql" | "mysql") || port == 0 {
        return Err(ContractError::Value);
    }
    host(server)?;
    label(db, 255)?;
    label(user, 255)?;
    label(query, 16_384)?;
    // A conservative transport policy, not SQL parsing or authorization.
    // The destination owner must review the exact prepared statement.
    if query
        .trim_end()
        .strip_suffix(';')
        .unwrap_or(query)
        .contains(';')
        || query.contains("--")
        || query.contains("/*")
        || ["'$TOPIC'", "'$PAYLOAD'", "\"$TOPIC\"", "\"$PAYLOAD\""]
            .iter()
            .any(|token| query.contains(token))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn prefix(value: &str) -> Result<()> {
    bound(value.len(), 1024)?;
    if value.starts_with('/')
        || value.contains(['\\', '?', '#', '%'])
        || value.contains(char::is_control)
        || value.split('/').any(|p| matches!(p, "." | ".."))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn header_name(key: &str) -> Result<()> {
    label(key, 128)?;
    if !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || [
            "host",
            "connection",
            "keep-alive",
            "upgrade",
            "te",
            "transfer-encoding",
            "content-length",
            "trailer",
            "proxy-authorization",
            "proxy-connection",
            "x-auth-token",
            "x-secret",
            "x-mqtt-topic",
            "x-mqtt-retain",
            "forwarded",
            "x-forwarded-host",
            "x-forwarded-proto",
            "x-forwarded-for",
            "cookie",
            "x-http-method-override",
        ]
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(key))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn header(key: &str, value: &str) -> Result<()> {
    header_name(key)?;
    label(value, 4096)?;
    if !value.is_ascii() || value.trim() != value {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn names(keys: &[&str]) -> Result<()> {
    bound(keys.len(), 32)?;
    for (i, key) in keys.iter().enumerate() {
        header_name(key)?;
        if keys.iter().take(i).any(|p| key.eq_ignore_ascii_case(p)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn headers(item: &Value) -> Result<()> {
    let Some(headers) = item.get("headers")? else {
        return Ok(());
    };
    let mut count = 0usize;
    output::visit(headers, |key, value| {
        count = count.saturating_add(1);
        bound(count, 32)?;
        value.with_text(|v| header(key, v))?
    })?;
    output::visit(headers, |key, _| {
        output::visit(headers, |other, _| {
            if key != other && key.eq_ignore_ascii_case(other) {
                return Err(ContractError::Duplicate);
            }
            Ok(())
        })
    })
}

pub(super) fn output(kind: &str, item: &Value) -> Result<()> {
    match kind {
        "s3_config" => {
            item.required("bucket_region")?
                .with_text(Region::parse)?
                .map_err(|_| ContractError::Value)?;
            item.required("bucket_name")?
                .with_text(|v| BucketName::new(v).map(|_| ()))?
                .map_err(|_| ContractError::Value)?;
            if let Some(key) = item.get("object_prefix")? {
                key.with_text(prefix)??;
            }
            if !item
                .required("strategy")?
                .with_text(|v| matches!(v, "per_message" | "per_topic"))?
            {
                return Err(ContractError::Value);
            }
        }
        "rest_config" => {
            let uri = item.required("uri")?;
            item.required("verb")?
                .with_text(|v| uri.with_text(|u| rest(v, u)))???;
            headers(item)?;
        }
        "db_config" => {
            let port = u16::try_from(item.required("port")?.unsigned()?)
                .map_err(|_| ContractError::Value)?;
            if port == 0 {
                return Err(ContractError::Value);
            }
            item.required("host")?.with_text(host)??;
            if let Some(engine) = item.get("engine")?
                && !engine.with_text(|v| matches!(v, "postgresql" | "mysql"))?
            {
                return Err(ContractError::Value);
            }
            for (key, n) in [
                ("dbname", 255),
                ("username", 255),
                ("password", 4096),
                ("query", 16_384),
            ] {
                item.required(key)?.with_text(|v| label(v, n))??;
            }
        }
        _ => return Err(ContractError::Value),
    }
    Ok(())
}
