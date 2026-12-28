use super::*;
use crate::endpoint::ReturnedUrl;

// Comparison only. Never return an authority selected by the server.
pub(super) fn https(url: &str) -> Result<(&str, u16, &str)> {
    bound(url.len(), 2048)?;
    valid(!url.contains(['@', '?', '#', '%', '\\']))?;
    ReturnedUrl::new(url).map_err(|_| ContractError::Value)?;
    let value = url.strip_prefix("https://").ok_or(ContractError::Value)?;
    let (authority, path) = value.split_once('/').unwrap_or((value, ""));
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|_| ContractError::Value)?),
        None => (authority, 443),
    };
    valid(
        port > 0
            && !host.ends_with(".localhost")
            && !host.ends_with(".internal")
            && !host.ends_with(".local")
            && !host.ends_with(".localdomain"),
    )?;
    Ok((host, port, path))
}

pub(super) fn grafana(url: &str, project: &str, dashboard: bool) -> Result<()> {
    let (host, port, path) = https(url)?;
    same(host.strip_suffix(".dashboard.cockpit.scaleway.com") == Some(project) && port == 443)?;
    if dashboard {
        valid(path.starts_with("d/") && path.len() > 2)
    } else {
        valid(path.is_empty())
    }
}

pub(super) fn source(
    url: &str,
    region: Region,
    kind: CockpitKind,
    expected: Option<&str>,
    project: &str,
) -> Result<()> {
    let (host, port, path) = https(url)?;
    let mut labels = host.split('.');
    let id = labels.next().ok_or(ContractError::Missing)?;
    uuid(id)?;
    same(
        expected.is_none_or(|v| v == id)
            && id != project
            && path.is_empty()
            && port == 443
            && labels.eq([kind.label(), "cockpit", region.as_str(), "scw", "cloud"]),
    )
}

pub(super) fn destination(url: &str, datadog: bool) -> Result<()> {
    let (host, port, path) = https(url)?;
    // No implicit default site, local endpoints, or forwarding the control token.
    valid(host != "api.scaleway.com" && host != "api.scaleway.ai")?;
    if datadog {
        valid(
            port == 443
                && path.is_empty()
                && matches!(
                    host,
                    "datadoghq.com"
                        | "datadoghq.eu"
                        | "us3.datadoghq.com"
                        | "us5.datadoghq.com"
                        | "ap1.datadoghq.com"
                        | "ap2.datadoghq.com"
                        | "ddog-gov.com"
                        | "app.datadoghq.com"
                        | "app.datadoghq.eu"
                ),
        )?;
    }
    Ok(())
}
