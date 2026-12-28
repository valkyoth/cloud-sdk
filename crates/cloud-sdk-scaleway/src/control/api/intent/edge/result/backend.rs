use super::*;

pub(super) fn check(s: Subject<'_>, data: &Value) -> Result<()> {
    let mut origin = None;
    for key in origin::SOURCES {
        if let Some(value) = present(data, key)? {
            if origin.replace((key, value)).is_some() {
                return Err(ContractError::Combination);
            }
        } else if s.get(key).is_some() {
            return Err(ContractError::Scope);
        }
    }
    let (key, value) = origin.ok_or(ContractError::Missing)?;
    let input = if s.get(key).is_some() {
        Some(nested(s, key)?)
    } else {
        None
    };
    if s.query("bucket_region").is_some() || s.query("bucket_name").is_some() {
        exact(key == "scaleway_s3")?;
    }
    if s.query("lb_id").is_some() {
        exact(key == "scaleway_lb")?;
    }
    match key {
        "scaleway_s3" => {
            value.required("bucket_name")?.with_text(origin::bucket)??;
            value.required("bucket_region")?.with_text(region)??;
            returned(s, value, "bucket_name")?;
            returned(s, value, "bucket_region")?;
            if let Some(req) = input {
                returned(req, value, "bucket_name")?;
                returned(req, value, "bucket_region")?;
                default_false(req, value, "is_website")?;
            }
            Ok(())
        }
        "scaleway_lb" => balancers(s, value, input),
        "scaleway_serverless_container" => serverless(input, value, "container_id"),
        "scaleway_serverless_function" => serverless(input, value, "function_id"),
        _ => Err(ContractError::Value),
    }
}

fn serverless(input: Option<Subject<'_>>, value: &Value, key: &str) -> Result<()> {
    value.required("region")?.with_text(region)??;
    identifier(value, key)?;
    if let Some(req) = input {
        returned(req, value, "region")?;
        returned(req, value, key)?;
    }
    Ok(())
}

fn default_false(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    let actual = present(data, key)?.map(Value::boolean).transpose()?;
    exact(actual.unwrap_or(false) == flag(s, key)?.unwrap_or(false))
}

fn balancers(s: Subject<'_>, value: &Value, input: Option<Subject<'_>>) -> Result<()> {
    let lbs = value.required("lbs")?.array()?;
    if lbs.is_empty() || lbs.len() > 32 {
        return Err(ContractError::Limit);
    }
    let http = match present(value, "health_check_mode")? {
        Some(mode) => mode.with_text(|name| match name {
            "http" => Ok(true),
            "tcp" => Ok(false),
            _ => Err(ContractError::Value),
        })??,
        None => false,
    };
    let requested = if let Some(req) = input {
        let expected = items(req, "lbs")?;
        exact(
            expected.len() == lbs.len()
                && (optional(req, "health_check_mode")? == Some("http")) == http,
        )?;
        Some(expected)
    } else {
        None
    };
    let filter = optional(s, "lb_id")?;
    let mut found = filter.is_none();
    for (i, lb) in lbs.iter().enumerate() {
        identifier(lb, "id")?;
        identifier(lb, "frontend_id")?;
        found |= lb.required("id")?.with_text(|v| Some(v) == filter)?;
        lb.required("zone")?
            .with_text(Zone::parse)?
            .map_err(|_| ContractError::Value)?;
        let host = present(lb, "domain_name")?;
        if let Some(v) = host {
            v.with_text(|v| if v.is_empty() { Ok(()) } else { domain(v) })??;
        }
        for other in lbs.iter().take(i) {
            if same(lb.required("id")?, other.required("id")?)?
                && same(lb.required("frontend_id")?, other.required("frontend_id")?)?
            {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(part) = requested.and_then(|rows| rows.get(i)) {
            let req = object(s, part)?;
            for name in ["id", "frontend_id", "zone", "domain_name"] {
                returned(req, lb, name)?;
            }
            if req.get("domain_name").is_none()
                && let Some(v) = host
            {
                equal(v, "")?;
            }
            default_false(req, lb, "is_ssl")?;
            default_false(req, lb, "has_websocket")?;
        }
    }
    exact(found)
}
