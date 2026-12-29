//! A checked response is an observation, never proof of asynchronous convergence.
use super::*;

pub(super) fn check(s: Subject<'_>, spec: &Spec, name: &str, data: &Value) -> Result<()> {
    let f = Fields(s.fields);
    if let Some(expected) = f.get("name") {
        echo(data.required("name")?, expected)?;
    }
    match (name, spec.method) {
        ("CreateLb" | "MigrateLb" | "AttachIpamIP" | "SubscribeToLb", Method::Post)
        | ("UpdateLb", Method::Put)
        | ("UnsubscribeFromLb", Method::Delete) => balancer(s, f, name, data),
        ("CreateIp", Method::Post) | ("UpdateIp", Method::Patch) => address(s, f, name, data),
        ("TransferToIpam", Method::Post) => {
            // The new IPAM ID does not have to equal the old flexible-IP ID.
            checked(data.required("id")?, uuid)?;
            resources::reference(s, data, "ip_srn")?;
            checked(data.required("ip_address")?, syntax::ip)
        }
        ("AttachPrivateNetwork", Method::Post) => {
            resources::network(s, data)?;
            echo(
                data.required("private_network_id")?,
                f.need("private_network_id")?,
            )?;
            selected(f, data, &["ipam_ids"])
        }
        ("CreateSubscriber", Method::Post) | ("UpdateSubscriber", Method::Put) => {
            resources::subscriber(s, data)?;
            selected(f, data, &["email_config", "webhook_config"])
        }
        ("CreateAcl", Method::Post) | ("UpdateAcl", Method::Put) => acl(s, f, data),
        ("SetAcls", Method::Put) => acls(s, f, data),
        ("CreateRoute", Method::Post) | ("UpdateRoute", Method::Put) => {
            traffic::route(s, data)?;
            selected(f, data, &["frontend_id", "backend_id", "match"])?;
            confirm_flag(
                f.child("match")?,
                data.required("match")?,
                "match_subdomains",
            )
        }
        ("CreateCertificate", Method::Post) | ("UpdateCertificate", Method::Put) => {
            traffic::certificate(s, data)?;
            let kind = data.required("type")?;
            if f.get("custom_certificate").is_some() {
                equal(kind, "custom")?;
            } else if f.get("letsencrypt").is_some() {
                if !kind.with_text(|t| matches!(t, "letsencryt" | "letsencrypt"))? {
                    return Err(ContractError::Scope);
                }
                if let Some(common) = present(data, "common_name")? {
                    echo(common, f.child("letsencrypt")?.need("common_name")?)?;
                }
            }
            Ok(())
        }
        ("CreateBackend" | "AddBackendServers", Method::Post)
        | ("RemoveBackendServers", Method::Delete)
        | ("SetBackendServers" | "UpdateBackend", Method::Put) => {
            traffic::backend(s, data)?;
            selected(
                f,
                data,
                &[
                    "forward_protocol",
                    "forward_port",
                    "forward_port_algorithm",
                    "sticky_sessions",
                    "sticky_sessions_cookie_name",
                    "health_check",
                    "proxy_protocol",
                    "ssl_bridging",
                    "ignore_ssl_server_verify",
                    "host",
                    "failover_host",
                ],
            )?;
            if matches!(name, "CreateBackend" | "UpdateBackend") {
                confirm_flag(f, data, "ignore_ssl_server_verify")?;
            }
            if f.get("server_ip").is_some() {
                pool_members(f.list("server_ip")?, data.required("pool")?.array()?, name)?;
            }
            Ok(())
        }
        ("UpdateHealthCheck", Method::Put) => {
            traffic::health(data)?;
            selected(
                f,
                data,
                &[
                    "port",
                    "check_delay",
                    "check_timeout",
                    "check_max_retries",
                    "check_send_proxy",
                    "transient_check_delay",
                ],
            )?;
            selected(f, data, &pool::PROBES)
        }
        ("CreateFrontend", Method::Post) | ("UpdateFrontend", Method::Put) => {
            traffic::frontend(s, data)?;
            echo(
                data.required("backend")?.required("id")?,
                f.need("backend_id")?,
            )?;
            selected(
                f,
                data,
                &[
                    "inbound_port",
                    "enable_http3",
                    "connection_rate_limit",
                    "enable_access_logs",
                ],
            )?;
            confirm_flag(f, data, "enable_http3")?;
            frontend_certs(f, data)
        }
        _ => Err(ContractError::Route),
    }
}

fn frontend_certs(f: Fields<'_>, data: &Value) -> Result<()> {
    let cert = present(data, "certificate")?;
    let ids = present(data, "certificate_ids")?
        .map(Value::array)
        .transpose()?;
    if let Some(old) = f.get("certificate_id") {
        if let Some(cert) = cert {
            echo(cert.required("id")?, old)?;
        }
        return match ids {
            Some([only]) => echo(only, old),
            None if cert.is_some() => Ok(()),
            _ => Err(ContractError::Scope),
        };
    }
    if f.get("certificate_ids").is_some() {
        selected(f, data, &["certificate_ids"])?;
    } else if cert.is_some() || ids.is_some_and(|v| !v.is_empty()) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn address(s: Subject<'_>, f: Fields<'_>, name: &str, data: &Value) -> Result<()> {
    resources::ip(s, data)?;
    if name == "CreateIp" {
        let address = data.required("ip_address")?.with_text(syntax::address)??;
        if address.is_ipv6() != f.on("is_ipv6") || present(data, "lb_id")?.is_some() {
            return Err(ContractError::Scope);
        }
    }
    selected(f, data, &["lb_id", "tags"])?;
    if let Some(value) = f.optional("reverse")? {
        let actual = data.required("reverse")?;
        if !actual.with_text(|s| {
            s.trim_end_matches('.')
                .eq_ignore_ascii_case(value.trim_end_matches('.'))
        })? {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn balancer(s: Subject<'_>, f: Fields<'_>, name: &str, data: &Value) -> Result<()> {
    resources::balancer(s, data)?;
    selected(f, data, &["ssl_compatibility_level", "tags"])?;
    if let Some(id) = f.get("subscriber_id") {
        echo(data.required("subscriber")?.required("id")?, id)?;
    }
    if name == "UnsubscribeFromLb" && present(data, "subscriber")?.is_some() {
        return Err(ContractError::Scope);
    }
    let ready = data.required("status")?.with_text(|v| v == "ready")?;
    if ready || name == "CreateLb" {
        selected(f, data, &["type"])?;
    }
    if name == "CreateLb" {
        created_addresses(f, data, ready)?;
    }
    if ready {
        for (request, response) in [("ip_ids", "ip"), ("ipam_ip_ids", "ipam_ips")] {
            if f.get(request).is_some() {
                let observed = data.required(response)?.array()?;
                for id in f.list(request)? {
                    member(observed, id)?;
                }
            }
        }
        if let Some(ip) = f.get("ip_id") {
            member(data.required("ip")?.array()?, ip)?;
        }
    }
    Ok(())
}

// Pending creation may omit an attachment, but it may not add one. Consume
// at most one new flexible address of each explicitly requested family.
fn created_addresses(f: Fields<'_>, data: &Value, ready: bool) -> Result<()> {
    let mut v4 = f.on("assign_flexible_ip");
    let mut v6 = f.on("assign_flexible_ipv6");
    for (response, request) in [("ip", "ip_ids"), ("ipam_ips", "ipam_ip_ids")] {
        let Some(items) = present(data, response)? else {
            continue;
        };
        let expected = if f.get(request).is_some() {
            f.list(request)?
        } else {
            &[]
        };
        for item in items.array()? {
            let id = item.required("id")?;
            if expected.iter().any(|wanted| echo(id, wanted).is_ok()) {
                continue;
            }
            if response != "ip" {
                return Err(ContractError::Scope);
            }
            if f.get("ip_id")
                .is_some_and(|wanted| echo(id, wanted).is_ok())
            {
                continue;
            }
            let address = item.required("ip_address")?.with_text(syntax::address)??;
            let allowed = if address.is_ipv6() { &mut v6 } else { &mut v4 };
            if !core::mem::take(allowed) {
                return Err(ContractError::Scope);
            }
        }
    }
    if ready && (v4 || v6) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn member(items: &[Value], expected: &Part<'_>) -> Result<()> {
    for ip in items {
        if echo(ip.required("id")?, expected).is_ok() {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

fn acl(s: Subject<'_>, f: Fields<'_>, item: &Value) -> Result<()> {
    traffic::acl(s, item)?;
    selected(f, item, &["index", "name", "match", "action"])?;
    for key in ["invert", "ips_edge_services"] {
        confirm_flag(f.child("match")?, item.required("match")?, key)?;
    }
    Ok(())
}

fn acls(s: Subject<'_>, f: Fields<'_>, data: &Value) -> Result<()> {
    let desired = f.list("acls")?;
    let actual = data.required("acls")?.array()?;
    if desired.len() != actual.len()
        || data.required("total_count")?.unsigned()?
            != u64::try_from(actual.len()).map_err(|_| ContractError::Limit)?
    {
        return Err(ContractError::Scope);
    }
    for (i, item) in actual.iter().enumerate() {
        unique_id(prior(actual, i)?, item, "id")?;
        let index = item.required("index")?.signed()?;
        for old in prior(actual, i)? {
            if old.required("index")?.signed()? == index {
                return Err(ContractError::Duplicate);
            }
        }
        let mut matched = false;
        for rule in desired {
            let rule = Fields::object(rule)?;
            if rule.need("index")?.integer()? == i128::from(index) {
                acl(s, rule, item)?;
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn selected(f: Fields<'_>, value: &Value, keys: &[&str]) -> Result<()> {
    for key in keys {
        if let Some(expected) = f.raw(key) {
            if matches!(expected, Part::Null) && present(value, key)?.is_none() {
                continue;
            }
            compare(expected, value.required(key)?)?;
        }
    }
    Ok(())
}

fn confirm_flag(f: Fields<'_>, value: &Value, key: &str) -> Result<()> {
    if present(value, key)?.is_some_and(|v| v.boolean() == Ok(true)) != f.on(key) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

// Only called on fields that should be echoed (never the private-key input).
fn compare(expected: &Part<'_>, value: &Value) -> Result<()> {
    match expected {
        Part::Object(fields) => {
            if value.kind() != Json::Object {
                return Err(ContractError::Value);
            }
            for field in *fields {
                selected(Fields(fields), value, &[field.field.name])?;
            }
            Ok(())
        }
        Part::Array(items) => {
            let actual = value.array()?;
            if actual.len() != items.len() {
                return Err(ContractError::Scope);
            }
            for (p, v) in items.iter().zip(actual) {
                compare(p, v)?;
            }
            Ok(())
        }
        Part::Bool(x) if *x == value.boolean()? => Ok(()),
        Part::Double(x)
            if value
                .with_number(|v| v.parse::<f64>().is_ok_and(|n| n.to_bits() == x.to_bits()))? =>
        {
            Ok(())
        }
        Part::Null if value.kind() == Json::Null => Ok(()),
        Part::Text(_) | Part::Unsigned(_) | Part::Signed(_) => echo(value, expected),
        _ => Err(ContractError::Scope),
    }
}

fn pool_members(items: &[Part<'_>], pool: &[Value], name: &str) -> Result<()> {
    limit(pool.len(), 256)?;
    let exact = matches!(name, "CreateBackend" | "SetBackendServers");
    if exact && items.len() != pool.len() {
        return Err(ContractError::Scope);
    }
    for requested in items {
        let ip = syntax::address(requested.text()?)?.to_canonical();
        let mut found = false;
        for observed in pool {
            if observed.with_text(syntax::address)??.to_canonical() == ip {
                if found {
                    return Err(ContractError::Duplicate);
                }
                found = true;
            }
        }
        if found == (name == "RemoveBackendServers") {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
