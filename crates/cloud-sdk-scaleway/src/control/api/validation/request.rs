use super::*;
use crate::control::api::{input::find, schema::Location};

pub(in crate::control::api) fn check(
    definition: &Definition,
    assigned: &[Assigned<'_>],
) -> Result<()> {
    let mut budget = Budget {
        nodes: 32_768,
        bytes: 8_388_608,
    };
    budget.record(0, definition, assigned)
}

struct Budget {
    nodes: usize,
    bytes: usize,
}

impl Budget {
    fn consume(&mut self, n: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(n).ok_or(ContractError::Limit)?;
        Ok(())
    }

    fn structured(&mut self, depth: usize, value: &Value) -> Result<()> {
        self.nodes = self.nodes.checked_sub(1).ok_or(ContractError::Limit)?;
        let next = depth
            .checked_add(1)
            .filter(|n| *n <= 32)
            .ok_or(ContractError::Limit)?;
        match value.kind() {
            Json::Null | Json::Boolean => Ok(()),
            Json::Number => value.with_number(|n| self.consume(n.len()))?,
            Json::Text => value.with_text(|s| self.consume(s.len()))?,
            Json::Array => {
                for item in value.array()? {
                    self.structured(next, item)?;
                }
                Ok(())
            }
            Json::Object => output::visit(value, |name, item| {
                self.consume(name.len())?;
                self.structured(next, item)
            }),
        }
    }

    fn record(&mut self, depth: usize, def: &Definition, fields: &[Assigned<'_>]) -> Result<()> {
        if depth > 32 {
            return Err(ContractError::Limit);
        }
        for f in def.fields {
            if f.required && find(fields, f.location, f.name).is_none() {
                return Err(ContractError::Missing);
            }
        }
        groups(def, |name| {
            fields
                .iter()
                .any(|pair| pair.field.name == name && !matches!(pair.part, Part::Null))
        })?;
        if def.money {
            let item = |name| find(fields, Location::Body, name).ok_or(ContractError::Missing);
            let units =
                i64::try_from(item("units")?.integer()?).map_err(|_| ContractError::Value)?;
            let nanos =
                i32::try_from(item("nanos")?.integer()?).map_err(|_| ContractError::Value)?;
            scalar::Money::new(item("currency_code")?.text()?, units, nanos)?;
        }
        for pair in fields {
            self.consume(pair.field.name.len())?;
            if !matches!(pair.field.location, Location::Body) && matches!(&pair.part, Part::Null) {
                return Err(ContractError::Value);
            }
            if matches!(pair.field.location, Location::Query)
                && matches!(&pair.part,Part::Array(items) if items.is_empty())
            {
                // A zero-length repeated-key query cannot be distinguished from absence.
                return Err(ContractError::Value);
            }
            self.part(depth, &pair.field.rule, &pair.part)?;
        }
        Ok(())
    }

    fn part(&mut self, depth: usize, rule: &Rule, part: &Part<'_>) -> Result<()> {
        self.nodes = self.nodes.checked_sub(1).ok_or(ContractError::Limit)?;
        let next = depth
            .checked_add(1)
            .filter(|n| *n <= 32)
            .ok_or(ContractError::Limit)?;
        match (rule.kind, part) {
            (_, Part::Null) if rule.nullable => Ok(()),
            (Kind::Boolean, Part::Bool(_)) => Ok(()),
            (Kind::Structured, Part::Structured(value)) => self.structured(next, value),
            (Kind::Csv, Part::Array(items)) => {
                for item in items {
                    let value = item.text()?;
                    if value.is_empty() || value.contains(',') || value.contains(char::is_control) {
                        return Err(ContractError::Value);
                    }
                    self.consume(value.len())?;
                }
                Ok(())
            }
            (Kind::F32, Part::Float(n)) if n.is_finite() => Ok(()),
            (Kind::F64, Part::Double(n)) if n.is_finite() => Ok(()),
            (Kind::U32 | Kind::U64, Part::Unsigned(_))
            | (Kind::I32 | Kind::I64, Part::Signed(_)) => range(rule, part.integer()?),
            (Kind::Binary, Part::Bytes(bytes)) => self.consume(bytes.len()),
            (Kind::Base64, Part::Bytes(bytes)) => {
                let size = base64_ng::STANDARD
                    .encoded_len(bytes.len())
                    .map_err(|_| ContractError::Limit)?;
                self.consume(size)?;
                count(rule, size)
            }
            (_, Part::Text(s)) => {
                self.consume(s.len())?;
                text(rule, s, true)
            }
            (Kind::Object(schema), Part::Object(fields)) => self.record(next, schema(), fields),
            (Kind::List(item), Part::Array(items)) => {
                count(rule, items.len())?;
                for value in items {
                    self.part(next, item, value)?;
                }
                Ok(())
            }
            (Kind::Map(item), Part::Map(items)) => {
                for (key, value) in items {
                    self.consume(key.len())?;
                    self.part(next, item, value)?;
                }
                Ok(())
            }
            _ => Err(ContractError::Value),
        }
    }
}
