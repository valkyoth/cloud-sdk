use super::*;
use Action::*;

fn endpoint(kind: &str) -> Result<&'static str> {
    match kind {
        "rest" => Ok("https://rest.iot.fr-par.scw.cloud"),
        "sigfox" => Ok("https://sigfox.iot.fr-par.scw.cloud"),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    match (op, r.action) {
        ("ListNetworks", InspectHub) => {
            if let Some(prefix) = text(s, "topic_prefix")?
                && !prefix.is_empty()
            {
                filters::literal(prefix)?;
            }
        }
        ("GetNetwork", InspectNetwork(id)) => bind(s, "network_id", id.as_str())?,
        (
            "CreateNetwork",
            Bridge {
                name,
                kind,
                prefix,
                existing,
            },
        ) => {
            if existing >= 100 {
                return Err(ContractError::Limit);
            }
            endpoint(kind)?;
            bind(s, "name", name)?;
            bind(s, "type", kind)?;
            let namespace = match prefix {
                Prefix::EntireHub => "",
                Prefix::Limited(value) => {
                    filters::literal(value)?;
                    value
                }
            };
            bind(s, "topic_prefix", namespace)?;
            return Ok(Credentials::IssueNetwork);
        }
        ("DeleteNetwork", DestroyNetwork(old)) => {
            observed(old.get(m::Network::ID)?, required(s, "network_id")?)?;
            observed(old.get(m::Network::HUB_ID)?, r.parent()?)?;
            observed(old.get(m::Network::REGION)?, Region::FrPar.as_str())?;
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(Credentials::None)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value, r: Review<'_>) -> Result<()> {
    match op {
        "ListNetworks" => page(data, "networks", "id", 100, |v| network(s, v, r)),
        "GetNetwork" => network(s, data, r),
        "CreateNetwork" => {
            network(s, data.required("network")?, r)?;
            data.required("secret")?.with_text(|v| {
                label(v, 4096)?;
                if !v.bytes().all(|b| b.is_ascii_graphic()) {
                    return Err(ContractError::Value);
                }
                Ok(())
            })?
        }
        _ => Err(ContractError::Route),
    }
}

fn network(s: Subject<'_>, v: &Value, r: Review<'_>) -> Result<()> {
    resource(s, v, "networks", "network_id", Some(r.parent()?))?;
    v.required("region")?;
    let kind = v.required("type")?;
    let expected = kind.with_text(endpoint)??;
    if let Some(t) = s.get("type") {
        echo(kind, t)?;
    }
    let prefix = v.required("topic_prefix")?;
    if let Some(p) = s.get("topic_prefix") {
        echo(prefix, p)?;
    }
    prefix.with_text(|v| {
        if v.is_empty() {
            Ok(())
        } else {
            filters::literal(v)
        }
    })??;
    // Comparison only. A network URL never receives control credentials.
    same(
        v.required("endpoint")?
            .with_text(|u| u == expected || u.strip_suffix('/') == Some(expected))?,
    )
}
