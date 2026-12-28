use super::*;

/// Stage identifiers are distinct from the *next* stage in a mutation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Backend,
    Cache,
    Dns,
    Route,
    Tls,
    Waf,
}

impl Kind {
    pub(super) const fn field(self) -> &'static str {
        match self {
            Self::Backend => "backend_stage_id",
            Self::Cache => "cache_stage_id",
            Self::Dns => "dns_stage_id",
            Self::Route => "route_stage_id",
            Self::Tls => "tls_stage_id",
            Self::Waf => "waf_stage_id",
        }
    }

    pub(super) const fn outgoing(self) -> &'static [Self] {
        use Kind::{Backend, Cache, Route, Tls, Waf};
        match self {
            Self::Backend => &[],
            Self::Cache => &[Backend, Waf, Route],
            Self::Dns => &[Tls, Cache, Backend],
            Self::Route => &[Waf, Backend],
            Self::Tls => &[Cache, Backend, Route, Waf],
            Self::Waf => &[Backend],
        }
    }
}

impl<'a> EdgeStage<'a> {
    pub(super) const fn parts(self) -> (Kind, ResourceId<'a>) {
        match self {
            Self::Backend(id) => (Kind::Backend, id),
            Self::Cache(id) => (Kind::Cache, id),
            Self::Dns(id) => (Kind::Dns, id),
            Self::Route(id) => (Kind::Route, id),
            Self::Tls(id) => (Kind::Tls, id),
            Self::Waf(id) => (Kind::Waf, id),
        }
    }
}

pub(super) fn check(s: Subject<'_>, op: &str, change: EdgeChange<'_>) -> Result<()> {
    use Kind::{Backend, Cache, Dns, Route, Tls, Waf};
    let (kind, method) = match op {
        "CreateBackendStage" => (Backend, Method::Post),
        "CreateCacheStage" => (Cache, Method::Post),
        "CreateDNSStage" => (Dns, Method::Post),
        "CreateRouteStage" => (Route, Method::Post),
        "CreateTLSStage" => (Tls, Method::Post),
        "CreateWafStage" => (Waf, Method::Post),
        "UpdateBackendStage" => (Backend, Method::Patch),
        "UpdateCacheStage" => (Cache, Method::Patch),
        "UpdateDNSStage" => (Dns, Method::Patch),
        "UpdateRouteStage" => (Route, Method::Patch),
        "UpdateTLSStage" => (Tls, Method::Patch),
        "UpdateWafStage" => (Waf, Method::Patch),
        "DeleteBackendStage" => (Backend, Method::Delete),
        "DeleteCacheStage" => (Cache, Method::Delete),
        "DeleteDNSStage" => (Dns, Method::Delete),
        "DeleteRouteStage" => (Route, Method::Delete),
        "DeleteTLSStage" => (Tls, Method::Delete),
        "DeleteWafStage" => (Waf, Method::Delete),
        "CreatePipeline"
        | "DeletePipeline"
        | "UpdatePipeline"
        | "SelectPlan"
        | "DeleteCurrentPlan"
        | "CreateVPCEndpoint"
        | "DeleteVPCEndpoint"
        | "SetPipelineVPCEndpoints" => return Err(ContractError::Intent),
        _ => return Err(ContractError::Route),
    };
    match (method, change) {
        (Method::Post, EdgeChange::CreateStage(pipeline, config)) => {
            target(s, "pipeline_id", pipeline)?;
            stage(s, kind, config, true)
        }
        (Method::Patch, EdgeChange::UpdateStage(id, config)) if kind != Backend => {
            target(s, kind.field(), id)?;
            stage(s, kind, config, false)
        }
        (Method::Patch, EdgeChange::UpdateBackendIn(id, pipeline, source)) if kind == Backend => {
            target(s, "backend_stage_id", id)?;
            target(s, "pipeline_id", pipeline)?;
            origin::bind(s, source)
        }
        (Method::Delete, EdgeChange::DeleteStage(stage)) => {
            let (reviewed, id) = stage.parts();
            confirm(reviewed == kind)?;
            target(s, kind.field(), id)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn forward(
    s: Subject<'_>,
    kind: Kind,
    next: Option<EdgeStage<'_>>,
    mandatory: bool,
) -> Result<()> {
    let mut found = None;
    for &dest in kind.outgoing() {
        if let Some(id) = optional(s, dest.field())?
            && (found.replace((dest, id)).is_some() || optional(s, kind.field())? == Some(id))
        {
            return Err(ContractError::Combination);
        }
    }
    if mandatory && found.is_none() {
        return Err(ContractError::Missing);
    }
    confirm(
        found
            == next.map(|stage| {
                let (k, id) = stage.parts();
                (k, id.as_str())
            }),
    )
}

fn stage(s: Subject<'_>, kind: Kind, config: EdgeConfig<'_>, create: bool) -> Result<()> {
    let next = match (kind, config) {
        (Kind::Backend, EdgeConfig::Backend(source)) => return origin::bind(s, source),
        (Kind::Cache, EdgeConfig::Cache { next, ttl, cookies }) => {
            let supplied = optional(s, "fallback_ttl")?;
            if let Some(value) = supplied {
                duration(value)?;
            }
            confirm(supplied == ttl && flag(s, "include_cookies")? == cookies)?;
            next
        }
        (
            Kind::Dns,
            EdgeConfig::Dns {
                next,
                fqdn,
                wildcard,
            },
        ) => {
            let name = match s.get("fqdns") {
                Some(Part::Array(names)) if names.len() == 1 => {
                    let value = names.first().ok_or(ContractError::Missing)?.text()?;
                    domain(value)?;
                    Some(value)
                }
                None => None,
                _ => return Err(ContractError::Combination),
            };
            confirm(name == fqdn && flag(s, "wildcard_domain")? == wildcard)?;
            if wildcard == Some(true)
                && (name.is_none() || !matches!(next, Some(EdgeStage::Tls(_))))
            {
                return Err(ContractError::Combination);
            }
            next
        }
        (Kind::Route, EdgeConfig::Route(next)) => Some(next),
        (Kind::Tls, EdgeConfig::Tls { next, certificate }) => {
            cert(s, certificate, create)?;
            next
        }
        (
            Kind::Waf,
            EdgeConfig::Waf {
                backend,
                mode,
                level,
                exclusions,
            },
        ) => {
            let action = optional(s, "mode")?;
            action.map(waf_mode).transpose()?;
            let sensitivity = s.get("paranoia_level").map(Part::integer).transpose()?;
            if sensitivity.is_some_and(|v| !(1..=4).contains(&v)) {
                return Err(ContractError::Value);
            }
            confirm(action == mode && sensitivity == level.map(i128::from))?;
            waf_exclusions(s, exclusions)?;
            backend.map(EdgeStage::Backend)
        }
        _ => return Err(ContractError::Intent),
    };
    forward(s, kind, next, create)
}

pub(super) fn duration(value: &str) -> Result<Duration> {
    let ttl = Duration::parse(value)?;
    if ttl <= Duration::new(0, 0)? || ttl > Duration::new(31_536_000, 0)? {
        return Err(ContractError::Value);
    }
    Ok(ttl)
}

fn cert(s: Subject<'_>, choice: Option<EdgeCertificate<'_>>, create: bool) -> Result<()> {
    let managed = flag(s, "managed_certificate")?;
    let sources = if create {
        s.get("secrets").map(|_| items(s, "secrets")).transpose()?
    } else if s.get("tls_secrets_config").is_some() {
        Some(items(nested(s, "tls_secrets_config")?, "tls_secrets")?)
    } else {
        None
    };
    match (managed, sources, choice) {
        (Some(true), None, Some(EdgeCertificate::Managed)) => Ok(()),
        (None, None, None) if !create => Ok(()),
        (Some(true), Some(_), _) | (Some(false), None, _) => Err(ContractError::Combination),
        (_, Some(secrets), Some(EdgeCertificate::Secrets(reviewed))) => {
            if secrets.is_empty() || secrets.len() > 16 {
                return Err(ContractError::Limit);
            }
            confirm(secrets.len() == reviewed.len())?;
            for (i, (part, (id, location))) in secrets.iter().zip(reviewed).enumerate() {
                let secret = object(s, part)?;
                target(secret, "secret_id", *id)?;
                confirm(required(secret, "region")? == location.as_str())?;
                if reviewed.iter().take(i).any(|(prev, _)| prev == id) {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn waf_mode(mode: &str) -> Result<()> {
    if matches!(mode, "disable" | "log_only" | "enable") {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

fn waf_exclusions(s: Subject<'_>, expected: Option<&[u32]>) -> Result<()> {
    if s.get("exclusion_rules").is_none() {
        return confirm(expected.is_none());
    }
    let rules = items(nested(s, "exclusion_rules")?, "rules")?;
    if rules.len() > 100 {
        return Err(ContractError::Limit);
    }
    let expected = expected.ok_or(ContractError::Intent)?;
    confirm(rules.len() == expected.len())?;
    for (i, (rule, id)) in rules.iter().zip(expected).enumerate() {
        let value = object(s, rule)?
            .get("rule_id")
            .ok_or(ContractError::Missing)?
            .integer()?;
        confirm(i128::from(*id) == value)?;
        if *id == 0 {
            return Err(ContractError::Value);
        }
        if expected.iter().take(i).any(|other| other == id) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}
