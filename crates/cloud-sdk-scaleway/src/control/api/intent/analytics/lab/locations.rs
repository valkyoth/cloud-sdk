use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::net::Ipv4Addr;

// Observation only. Spark master endpoints are not API origins, and notebook
// URLs must not carry bearer material such as query tokens or userinfo.
fn location(value: &str, master: bool) -> Result<()> {
    text(value, 2048)?;
    valid(!value.contains(['@', '?', '#', '\\', '%']) && !value.contains("/../"))?;
    if value.starts_with("https://") {
        crate::endpoint::ReturnedUrl::new(value).map_err(|_| ContractError::Value)?;
        return Ok(());
    }
    let raw = value
        .strip_prefix(if master { "spark://" } else { "http://" })
        .ok_or(ContractError::Value)?;
    let address = raw.strip_suffix('/').unwrap_or(raw);
    let (host, port) = address.rsplit_once(':').ok_or(ContractError::Value)?;
    let port = crate::wire::scalar::parse_u32(port)?;
    valid((1..=65535).contains(&port))?;
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return valid(ip.is_private());
    }
    // A Spark master can have a private DNS name rather than a numeric IP.
    valid(master && host != "localhost" && host.bytes().any(|b| b.is_ascii_alphabetic()))?;
    EndpointIdentity::new(EndpointScheme::Https, host, 443, "/")
        .map_err(|_| ContractError::Value)?;
    Ok(())
}

pub(super) fn check(data: &Value, main: &Value, notebook: bool) -> Result<()> {
    for (row, key, master) in [
        (data, "notebook_url", false),
        (data, "notebook_master_url", true),
        (main, "spark_ui_url", false),
        (main, "spark_master_url", true),
    ] {
        if let Some(value) = response::present(row, key)? {
            value.with_text(|v| {
                if v.is_empty() {
                    return Ok(());
                }
                if key.starts_with("notebook") {
                    valid(notebook)?;
                }
                location(v, master)
            })??;
        }
    }
    Ok(())
}
