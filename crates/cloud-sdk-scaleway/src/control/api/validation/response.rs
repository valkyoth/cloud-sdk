use super::*;

// The protected decoder has already enforced a 32-level depth limit,
// bounded collection sizes and unique decoded object names.
pub(in crate::control::api) fn check(def: &Definition, value: &Value) -> Result<()> {
    if value.kind() != Json::Object {
        return Err(ContractError::Value);
    }
    for field in def.fields {
        if let Some(node) = value.get(field.name)? {
            validate(&field.rule, node)?;
        } else if field.required {
            return Err(ContractError::Missing);
        }
    }
    groups(def, |name| {
        value
            .get(name)
            .is_ok_and(|v| v.is_some_and(|node| node.kind() != Json::Null))
    })?;
    if def.money {
        let units = signed(value.required("units")?)?;
        let nanos =
            i32::try_from(signed(value.required("nanos")?)?).map_err(|_| ContractError::Value)?;
        value
            .required("currency_code")?
            .with_text(|s| scalar::Money::new(s, units, nanos))??;
    }
    Ok(())
}

fn validate(rule: &Rule, v: &Value) -> Result<()> {
    if v.kind() == Json::Null && rule.nullable {
        return Ok(());
    }
    match rule.kind {
        Kind::Point => Measurement::read(v).map(|_| ()),
        Kind::Structured => Ok(()),
        Kind::Boolean => v.boolean().map(|_| ()).map_err(Into::into),
        Kind::U32 => range(
            rule,
            i128::from(u32::try_from(v.unsigned()?).map_err(|_| ContractError::Value)?),
        ),
        Kind::U64 => range(rule, i128::from(unsigned(v)?)),
        Kind::I32 => range(
            rule,
            i128::from(i32::try_from(v.signed()?).map_err(|_| ContractError::Value)?),
        ),
        Kind::I64 => range(rule, i128::from(signed(v)?)),
        Kind::F32 | Kind::F64 => {
            let finite = v.with_number(|s| match rule.kind {
                Kind::F32 => s.parse::<f32>().is_ok_and(f32::is_finite),
                _ => s.parse::<f64>().is_ok_and(f64::is_finite),
            })?;
            if !finite {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        Kind::Object(def) => check(def(), v),
        Kind::List(item) => {
            let array = v.array()?;
            count(rule, array.len())?;
            for value in array {
                validate(item, value)?;
            }
            Ok(())
        }
        Kind::Map(item) => output::visit(v, |key, value| {
            if key.is_empty() || key.contains(char::is_control) {
                return Err(ContractError::Value);
            }
            validate(item, value)
        }),
        _ => v.with_text(|s| text(rule, s, false))?,
    }
}
