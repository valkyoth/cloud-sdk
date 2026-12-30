//! Review route conflicts against one independently paged frontend snapshot.
use super::*;

enum Selector<'a> {
    Host(&'a str, bool),
    Prefix(&'a str),
}

fn selector<'a>(f: Fields<'a>, protocol: &str) -> Result<Selector<'a>> {
    let subdomains = f.on("match_subdomains");
    match (
        protocol,
        f.optional("sni")?,
        f.optional("host_header")?,
        f.optional("path_begin")?,
    ) {
        ("tcp", Some(sni), None, None) => {
            syntax::domain(sni)?;
            Ok(Selector::Host(
                sni.trim_start_matches("*."),
                subdomains || sni.starts_with("*."),
            ))
        }
        ("http", None, Some(host), None) => {
            syntax::header_host(host)?;
            let name = match host.rsplit_once(':') {
                Some((name, _)) if !host.ends_with(']') => name,
                _ => host,
            };
            Ok(Selector::Host(name, subdomains))
        }
        ("http", None, None, Some(path)) if !subdomains => {
            syntax::path(path)?;
            if path.contains(['?', '%']) {
                return Err(ContractError::Value);
            }
            Ok(Selector::Prefix(path))
        }
        _ => Err(ContractError::Combination),
    }
}

fn inside(child: &str, parent: &str) -> bool {
    child.match_indices('.').any(|(i, _)| {
        child
            .get(i..)
            .and_then(|v| v.strip_prefix('.'))
            .is_some_and(|s| s.eq_ignore_ascii_case(parent))
    })
}

fn overlaps(first: &Selector<'_>, second: &Selector<'_>) -> bool {
    match (first, second) {
        (Selector::Host(a, sub_a), Selector::Host(b, sub_b)) => {
            let ipv6 = |host: &str| {
                host.strip_prefix('[')?
                    .strip_suffix(']')?
                    .parse::<core::net::Ipv6Addr>()
                    .ok()
            };
            a.eq_ignore_ascii_case(b)
                || *sub_a && inside(b, a)
                || *sub_b && inside(a, b)
                || ipv6(a).is_some_and(|ip| ipv6(b) == Some(ip))
        }
        (Selector::Prefix(a), Selector::Prefix(b)) => a.starts_with(b) || b.starts_with(a),
        // A single request can match both; there is no priority on a route.
        _ => true,
    }
}

pub(super) fn route(s: Subject<'_>, f: Fields<'_>, review: LbReview<'_>) -> Result<()> {
    let routes = review.routes.ok_or(ContractError::Intent)?;
    if routes.frontend_lb != routes.backend_lb
        || routes.backend.as_str() != f.text("backend_id")?
        || f.optional("frontend_id")?
            .is_some_and(|id| id != routes.frontend.as_str())
    {
        return Err(ContractError::Scope);
    }
    limit(routes.existing.len(), 256)?;
    let rule = selector(f.child("match")?, routes.protocol)?;
    let updating = s.path("route_id").map(Part::text).transpose()?;
    let mut found = updating.is_none();
    for (i, (id, current)) in routes.existing.iter().enumerate() {
        if prior(routes.existing, i)?.iter().any(|(old, _)| old == id) {
            return Err(ContractError::Duplicate);
        }
        let observed = selector(Fields(&current.values), routes.protocol)?;
        if Some(id.as_str()) == updating {
            found = true;
        } else if overlaps(&rule, &observed) {
            return Err(ContractError::Combination);
        }
    }
    if !found {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn acls(items: &[Part<'_>]) -> Result<()> {
    for (i, item) in items.iter().enumerate() {
        let f = Fields::object(item)?;
        acl(f)?;
        let index = f.need("index")?.integer()?;
        for previous in prior(items, i)? {
            if Fields::object(previous)?.need("index")?.integer()? == index {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn acl(f: Fields<'_>) -> Result<()> {
    syntax::label(f.text("name")?)?;
    if let Some(description) = f.optional("description")? {
        limit(description.len(), 4096)?;
    }
    if f.need("index")?.integer()? < 0 {
        return Err(ContractError::Value);
    }
    predicate(f.child("match")?)?;
    let action = f.child("action")?;
    if action.text("type")? == "redirect" {
        let redirect = action.child("redirect")?;
        let scheme = redirect.text("type")? == "scheme";
        let target = redirect.text("target")?;
        syntax::redirect(target, scheme)?;
        if scheme && !matches!(target, "http" | "https" | "ftp" | "git") {
            return Err(ContractError::Value);
        }
        if let Some(code) = redirect.get("code")
            && !matches!(code.integer()?, 301 | 302 | 303 | 307 | 308)
        {
            return Err(ContractError::Value);
        }
    } else if action.get("redirect").is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn predicate(f: Fields<'_>) -> Result<()> {
    let ips = f.get("ip_subnet").is_some();
    let edge = f.on("ips_edge_services");
    let filter = f
        .optional("http_filter")?
        .filter(|s| *s != "acl_http_filter_none");
    if ips {
        unique_inputs(f.list("ip_subnet")?, |text| {
            if text.contains('/') {
                acl::Network::parse(text).map(|_| ())
            } else {
                syntax::ip(text)
            }
        })?;
    }
    if edge && ips {
        return Err(ContractError::Combination);
    }
    if let Some(kind) = filter {
        let values = f.list("http_filter_value")?;
        let check = if kind == "path_begin" {
            syntax::path
        } else {
            syntax::label
        };
        unique_inputs(values, check)?;
        if kind == "http_header_match" {
            pool::token(f.text("http_filter_option")?)?;
        } else if f.get("http_filter_option").is_some() {
            return Err(ContractError::Combination);
        }
    } else if (!ips && !edge)
        || f.get("http_filter_option").is_some()
        || f.get("http_filter_value").is_some()
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}
