use super::*;

/// A version-specific model still needs to agree with the requested resource.
pub(super) fn identity(s: Subject<'_>, item: &Value, kind: &str) -> Result<()> {
    let observed = item.required("id")?;
    observed.with_text(id)??;
    zone(s, item)?;
    if let Some(value) = item.get("srn")? {
        value.with_text(|value| {
            let resource = Srn::parse(value).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    s.destination.service(),
                    s.destination.locality(),
                    None,
                    kind,
                )
                .map_err(|_| ContractError::Scope)?;
            equal(observed, resource.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn zone(s: Subject<'_>, item: &Value) -> Result<()> {
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    equal(item.required("zone")?, zone.as_str())
}

pub(super) fn v1_owner(s: Subject<'_>, item: &Value) -> Result<()> {
    check_text(item, &["organization", "project"], id)?;
    if let Some(expected) = s.account().organization() {
        equal(item.required("organization")?, expected.as_str())?;
    }
    if let Some(expected) = s.account().project() {
        equal(item.required("project")?, expected.as_str())?;
    }
    Ok(())
}

pub(super) fn page(
    data: &Value,
    field: &str,
    unique: &str,
    check: impl Fn(&Value) -> Result<()>,
) -> Result<()> {
    let items = data.required(field)?.array()?;
    // Check this before pairwise comparisons; generic page validation runs afterwards.
    if items.len() > 100 {
        return Err(ContractError::Limit);
    }
    for (n, item) in items.iter().enumerate() {
        check(item)?;
        let value = item.required(unique)?;
        value.with_text(|text| {
            for earlier in items.iter().take(n) {
                if earlier.required(unique)?.with_text(|other| other == text)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn size(item: &Value) -> Result<()> {
    if validation::unsigned(item.required("size")?)? == 0 {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn constraints(item: &Value, lower: &str, upper: &str) -> Result<()> {
    if validation::unsigned(item.required(lower)?)? > validation::unsigned(item.required(upper)?)? {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn server_type(item: &Value, cpu: &str, memory: &str) -> Result<()> {
    if validation::unsigned(item.required(cpu)?)? == 0
        || validation::unsigned(item.required(memory)?)? == 0
    {
        return Err(ContractError::Value);
    }
    for price in ["monthly_price", "hourly_price"] {
        if let Some(p) = item.get(price)?
            && p.with_number(|n| n.starts_with('-'))?
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(c) = item.get("volumes_constraint")? {
        constraints(c, "min_size", "max_size")?;
    }
    if let Some(c) = item.get("per_volume_constraint")?
        && let Some(local) = c.get("l_ssd")?
    {
        constraints(local, "min_size", "max_size")?;
    }
    Ok(())
}

pub(super) fn counts(data: &Value, servers: &str, subset: &str, by_type: &str) -> Result<()> {
    let total = validation::unsigned(data.required(servers)?)?;
    if let Some(value) = data.get(subset)?
        && validation::unsigned(value)? > total
    {
        return Err(ContractError::Combination);
    }
    if let Some(types) = data.get(by_type)? {
        let mut remaining = total;
        output::visit(types, |label, value| {
            name(label)?;
            remaining = remaining
                .checked_sub(validation::unsigned(value)?)
                .ok_or(ContractError::Combination)?;
            Ok(())
        })?;
    }
    Ok(())
}
