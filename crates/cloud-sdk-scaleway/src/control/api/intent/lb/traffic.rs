//! Checked, inert observations. No certificate, URI or unknown state becomes authority.
use super::*;
use resources::{identity, parent};

pub(super) fn health(v: &Value) -> Result<()> {
    syntax::port(i128::from(v.required("port")?.signed()?))?;
    for metric in ["check_delay", "check_timeout"] {
        if let Some(duration) = v.get(metric)?
            && !duration
                .with_number(|s| s.parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.0))?
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(count) = v.get("check_max_retries")? {
        count.unsigned()?;
    }
    for kind in ["http_config", "https_config"] {
        if let Some(config) = present(v, kind)? {
            checked(config.required("uri")?, syntax::path)?;
            checked(config.required("method")?, syntax::method)?;
            optional_text(config, "host_header", syntax::header_host)?;
            optional_text(config, "sni", syntax::dns)?;
            if let Some(code) = present(config, "code")?
                && !(100..=599).contains(&code.unsigned()?)
            {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn backend(s: Subject<'_>, v: &Value) -> Result<()> {
    parent(s, v)?;
    v.required("forward_port")?;
    v.required("forward_protocol")?;
    backend_fields(s, v)
}

fn backend_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "backends", "backend_id")?;
    if let Some(port) = v.get("forward_port")? {
        syntax::port(i128::from(port.signed()?))?;
    }
    for key in [
        "forward_protocol",
        "forward_port_algorithm",
        "sticky_sessions",
        "proxy_protocol",
    ] {
        optional_text(v, key, syntax::label)?;
    }
    if let Some(pool) = v.get("pool")? {
        for ip in pool.array()? {
            checked(ip, syntax::ip)?;
        }
    }
    if let Some(h) = v.get("health_check")? {
        health(h)?;
    }
    for key in ["host", "failover_host"] {
        optional_text(v, key, syntax::header_host)?;
    }
    Ok(())
}

pub(super) fn certificate(s: Subject<'_>, v: &Value) -> Result<()> {
    parent(s, v)?;
    certificate_fields(s, v)
}

fn certificate_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "certificates", "certificate_id")?;
    checked(v.required("status")?, syntax::label)?;
    checked(v.required("type")?, syntax::label)?;
    if let Some(names) = v.get("subject_alternative_name")? {
        for name in names.array()? {
            checked(name, syntax::label)?;
        }
    }
    Ok(())
}

// The decoder bounds nesting and total nodes. Check even unknown extensions:
// certificates are metadata-only, never an export of submitted key material.
pub(super) fn metadata(v: &Value) -> core::result::Result<(), crate::wire::CodecError> {
    use crate::wire::CodecError;
    match v.kind() {
        Json::Array => v.array()?.iter().try_for_each(metadata),
        Json::Text if v.with_text(|s| s.contains("-----BEGIN "))? => Err(CodecError::InvalidJson),
        Json::Object => v.visit_fields(|name, field| {
            if [
                "private_key",
                "privateKey",
                "key",
                "certificate_chain",
                "certificateChain",
                "custom_certificate",
                "customCertificate",
                "pem",
            ]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
            {
                return Err(CodecError::InvalidJson);
            }
            metadata(field)
        }),
        _ => Ok(()),
    }
}

fn same_parent(s: Subject<'_>, v: &Value, child: &Value) -> Result<()> {
    if let Some(child_parent) = child.get("lb")? {
        parent(s, child)?;
        if let Some(lb) = v.get("lb")? {
            same(lb.required("id")?, child_parent.required("id")?)?;
        }
    }
    Ok(())
}

pub(super) fn frontend(s: Subject<'_>, v: &Value) -> Result<()> {
    v.required("inbound_port")?;
    v.required("backend")?;
    frontend_fields(s, v)
}

fn frontend_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "frontends", "frontend_id")?;
    parent(s, v)?;
    if let Some(port) = v.get("inbound_port")? {
        syntax::port(i128::from(port.signed()?))?;
    }
    if let Some(target) = v.get("backend")? {
        same_parent(s, v, target)?;
        backend_fields(s, target)?;
    }
    if let Some(cert) = v.get("certificate")? {
        same_parent(s, v, cert)?;
        certificate_fields(s, cert)?;
    }
    if let Some(ids) = v.get("certificate_ids")? {
        let ids = ids.array()?;
        limit(ids.len(), 256)?;
        if let Some(cert) = present(v, "certificate")? {
            let id = cert.required("id")?;
            if !ids.iter().any(|observed| same(observed, id).is_ok()) {
                return Err(ContractError::Scope);
            }
        }
        for (i, id) in ids.iter().enumerate() {
            checked(id, uuid)?;
            if prior(ids, i)?
                .iter()
                .any(|previous| same(previous, id).is_ok())
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn route(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "routes", "route_id")?;
    let frontend = v.required("frontend_id")?;
    checked(frontend, uuid)?;
    checked(v.required("backend_id")?, uuid)?;
    if let Some(filter) = s.query("frontend_id") {
        echo(frontend, filter)?;
    }
    // Generated group validation enforces at most one. A usable route
    // must also specify which property actually selects the traffic.
    let rule = v.required("match")?;
    if let Some(sni) = present(rule, "sni")? {
        checked(sni, syntax::domain)
    } else if let Some(host) = present(rule, "host_header")? {
        checked(host, syntax::header_host)
    } else if let Some(path) = present(rule, "path_begin")? {
        checked(path, syntax::path)
    } else {
        Err(ContractError::Combination)
    }
}

pub(super) fn acl(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "acls", "acl_id")?;
    v.required("index")?.unsigned()?;
    let rule = v.required("match")?;
    if let Some(subnets) = rule.get("ip_subnet")? {
        for subnet in subnets.array()? {
            if subnet.kind() != Json::Null {
                checked(subnet, syntax::subnet)?;
            }
        }
    }
    let action = v.required("action")?;
    let kind = action.required("type")?;
    checked(kind, syntax::label)?;
    if let Some(redirect) = action.get("redirect")? {
        if kind.with_text(|t| matches!(t, "allow" | "deny"))? {
            return Err(ContractError::Combination);
        }
        let scheme = redirect.required("type")?.with_text(|v| v == "scheme")?;
        redirect
            .required("target")?
            .with_text(|target| syntax::redirect(target, scheme))??;
        if let Some(code) = present(redirect, "code")?
            && !matches!(code.unsigned()?, 301 | 302 | 303 | 307 | 308)
        {
            return Err(ContractError::Value);
        }
    } else if kind.with_text(|t| t == "redirect")? {
        return Err(ContractError::Missing);
    }
    if let Some(parent) = v.get("frontend")? {
        frontend_fields(s, parent)?;
    } else if s.path("frontend_id").is_some() {
        return Err(ContractError::Scope);
    }
    Ok(())
}
