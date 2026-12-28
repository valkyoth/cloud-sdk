use super::*;
use config::Kind::{self, Backend, Cache, Dns, Route, Tls, Waf};

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let kind = match op {
        "GetBackendStage" | "CreateBackendStage" | "UpdateBackendStage" => Backend,
        "GetCacheStage" | "CreateCacheStage" | "UpdateCacheStage" => Cache,
        "GetDNSStage" | "CreateDNSStage" | "UpdateDNSStage" => Dns,
        "GetRouteStage" | "CreateRouteStage" | "UpdateRouteStage" => Route,
        "GetTLSStage" | "CreateTLSStage" | "UpdateTLSStage" => Tls,
        "GetWafStage" | "CreateWafStage" | "UpdateWafStage" => Waf,
        "ListBackendStages" | "SearchBackendStages" => Backend,
        "ListCacheStages" => Cache,
        "ListDNSStages" => Dns,
        "ListRouteStages" => Route,
        "ListTLSStages" => Tls,
        "ListWafStages" | "SearchWafStages" => Waf,
        _ => return Err(ContractError::Route),
    };
    if op.starts_with("List") || op.starts_with("Search") {
        let rows = rows(data, "stages", 100, false)?;
        ids(rows)?;
        rows.iter().try_for_each(|v| stage(s, kind, v))
    } else {
        stage(s, kind, data)
    }
}

pub(super) fn linked(s: Subject<'_>, data: &Value, pipeline: &Value) -> Result<()> {
    // Unlike a single-stage GET, this operation contains the whole graph. Never
    // resolve a link against a matching UUID in another pipeline or stage kind.
    for kind in [Backend, Cache, Dns, Route, Tls, Waf] {
        let stages = collection(data, kind)?;
        ids(stages)?;
        for item in stages {
            exact(same(item.required("pipeline_id")?, pipeline)?)?;
            stage(s, kind, item)?;
            for &out in kind.outgoing() {
                if let Some(target) = present(item, out.field())? {
                    let mut found = false;
                    for child in collection(data, out)? {
                        if same(target, child.required("id")?)? {
                            found = true;
                            break;
                        }
                    }
                    exact(found)?;
                }
            }
        }
    }
    Ok(())
}

fn collection(data: &Value, kind: Kind) -> Result<&[Value]> {
    let field = match kind {
        Backend => "backend_stages",
        Cache => "cache_stages",
        Dns => "dns_stages",
        Route => "route_stages",
        Tls => "tls_stages",
        Waf => "waf_stages",
    };
    let items = data.required(field)?.array()?;
    if items.len() > 256 {
        return Err(ContractError::Limit);
    }
    Ok(items)
}

fn stage(s: Subject<'_>, kind: Kind, data: &Value) -> Result<()> {
    identity(s, data, kind.field())?;
    identifier(data, "pipeline_id")?;
    returned(s, data, "pipeline_id")?;
    status(data)?;
    if kind == Backend {
        return backend::check(s, data);
    }
    let dest = link(data, kind, data.required("id")?)?;
    for out in kind.outgoing() {
        returned(s, data, out.field())?;
    }
    match kind {
        Cache => {
            let actual = data
                .required("fallback_ttl")?
                .with_text(config::duration)??;
            if let Some(ttl) = optional(s, "fallback_ttl")? {
                exact(config::duration(ttl)? == actual)?;
            }
            bool_field(s, data, "include_cookies")
        }
        Dns => dns(s, data, dest),
        Tls => tls(s, data),
        Waf => waf(s, data),
        Route => Ok(()),
        Backend => Err(ContractError::Route),
    }
}

pub(super) fn link(data: &Value, kind: Kind, owner: &Value) -> Result<Kind> {
    let mut found = None;
    for &dest in kind.outgoing() {
        if let Some(value) = present(data, dest.field())? {
            value.with_text(id)??;
            if same(value, owner)? || found.replace(dest).is_some() {
                return Err(ContractError::Combination);
            }
        }
    }
    found.ok_or(ContractError::Missing)
}

fn dns(s: Subject<'_>, data: &Value, dest: Kind) -> Result<()> {
    for name in ["default_fqdn", "default_private_fqdn"] {
        if let Some(value) = present(data, name)? {
            value.with_text(|v| if v.is_empty() { Ok(()) } else { domain(v) })??;
        }
    }
    let names = present(data, "fqdns")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if names.len() > 1 {
        return Err(ContractError::Limit);
    }
    if let Some(name) = names.first() {
        name.with_text(domain)??;
    }
    if s.get("fqdns").is_some() {
        let custom = items(s, "fqdns")?.first().ok_or(ContractError::Missing)?;
        echo(names.first().ok_or(ContractError::Missing)?, custom)?;
    }
    if present(data, "wildcard_domain")?.is_some_and(|v| v.boolean() == Ok(true))
        && (dest != Tls || names.is_empty())
    {
        return Err(ContractError::Combination);
    }
    bool_field(s, data, "wildcard_domain")
}

fn tls(s: Subject<'_>, data: &Value) -> Result<()> {
    let managed = data.required("managed_certificate")?.boolean()?;
    bool_field(s, data, "managed_certificate")?;
    let secrets = present(data, "secrets")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if managed != secrets.is_empty() {
        return Err(ContractError::Combination);
    }
    if secrets.len() > 16 {
        return Err(ContractError::Limit);
    }
    unique(secrets, |v| Ok(v.required("secret_id")?))?;
    let expected = if s.get("tls_secrets_config").is_some() {
        Some(items(nested(s, "tls_secrets_config")?, "tls_secrets")?)
    } else if s.get("secrets").is_some() {
        Some(items(s, "secrets")?)
    } else {
        None
    };
    if let Some(request) = expected {
        exact(secrets.len() == request.len())?;
    }
    let mut matches = false;
    for (i, secret) in secrets.iter().enumerate() {
        identifier(secret, "secret_id")?;
        secret.required("region")?.with_text(region)??;
        if let Some(part) = expected.and_then(|v| v.get(i)) {
            let input = object(s, part)?;
            returned(input, secret, "secret_id")?;
            returned(input, secret, "region")?;
        }
        let (key, location) = (optional(s, "secret_id")?, optional(s, "secret_region")?);
        matches |= secret
            .required("secret_id")?
            .with_text(|v| key.is_none_or(|k| k == v))?
            && secret
                .required("region")?
                .with_text(|v| location.is_none_or(|r| r == v))?;
    }
    exact(matches || (s.query("secret_id").is_none() && s.query("secret_region").is_none()))
}

fn waf(s: Subject<'_>, data: &Value) -> Result<()> {
    data.required("mode")?.with_text(config::waf_mode)??;
    let level = validation::unsigned(data.required("paranoia_level")?)?;
    if !(1..=4).contains(&level) {
        return Err(ContractError::Value);
    }
    returned(s, data, "mode")?;
    returned(s, data, "paranoia_level")?;
    let rules = present(data, "exclusion_rules")?
        .map(Value::array)
        .transpose()?;
    let expected = if s.get("exclusion_rules").is_some() {
        Some(items(nested(s, "exclusion_rules")?, "rules")?)
    } else {
        None
    };
    if let Some(request) = expected {
        exact(rules.is_some_and(|r| r.len() == request.len()))?;
    }
    let rules = rules.unwrap_or_default();
    if rules.len() > 100 {
        return Err(ContractError::Limit);
    }
    for (i, rule) in rules.iter().enumerate() {
        let id = validation::unsigned(rule.required("rule_id")?)?;
        if id == 0 {
            return Err(ContractError::Value);
        }
        for other in rules.iter().take(i) {
            if validation::unsigned(other.required("rule_id")?)? == id {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(part) = expected.and_then(|v| v.get(i)) {
            returned(object(s, part)?, rule, "rule_id")?;
        }
    }
    Ok(())
}
