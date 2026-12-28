use super::*;
use crate::control::api::schema::{Kind, Location};
use crate::control::domain::v2beta1::registrar::ListInboundTransfers;
use alloc::vec::Vec;

pub(super) fn filters<O: Operation>(mut record: Record<'_, O>) -> Result<Record<'_, O>> {
    // This constructor requires a page. Consume its initial 1 once so the
    // numbered driver supplies the only page field on every request.
    if O::ID == ListInboundTransfers::ID {
        let start = record
            .values
            .iter()
            .position(|pair| {
                pair.field.location == Location::Query
                    && pair.field.name == ListInboundTransfers::PAGE.name()
                    && pair.field.required
                    && matches!(pair.part, Part::Signed(1))
            })
            .ok_or(ContractError::Combination)?;
        record.values.remove(start);
    }
    if record.values.iter().any(|pair| {
        pair.field.location == Location::Query
            && matches!(
                pair.field.name,
                "page" | "page_token" | "page_size" | "per_page"
            )
    }) {
        return Err(ContractError::Combination);
    }
    Ok(record)
}

fn scalar<'a>(part: &Part<'a>) -> Result<Part<'a>> {
    Ok(match *part {
        Part::Text(value) => Part::Text(value),
        Part::Bool(value) => Part::Bool(value),
        Part::Unsigned(value) => Part::Unsigned(value),
        Part::Signed(value) => Part::Signed(value),
        Part::Double(value) => Part::Double(value),
        Part::Float(value) => Part::Float(value),
        _ => return Err(ContractError::Value),
    })
}

fn filter<'a>(entry: &Assigned<'a>) -> Result<Assigned<'a>> {
    if !matches!(entry.field.location, Location::Query | Location::Path) {
        return Err(ContractError::Combination);
    }
    let part = if let Part::Array(array) = &entry.part {
        let mut values = Vec::new();
        values
            .try_reserve_exact(array.len())
            .map_err(|_| ContractError::Allocation)?;
        for part in array {
            values.push(scalar(part)?);
        }
        Part::Array(values)
    } else {
        scalar(&entry.part)?
    };
    Ok(Assigned {
        field: entry.field,
        part,
    })
}

fn member<O: Operation>(name: &str) -> Result<&'static Member> {
    O::definition()
        .fields
        .iter()
        .copied()
        .find(|f| f.location == Location::Query && f.name == name)
        .ok_or(ContractError::Missing)
}

fn number<O: Operation>(name: &str, value: u64) -> Result<Assigned<'static>> {
    let field = member::<O>(name)?;
    let part = match field.rule.kind {
        Kind::I32 | Kind::I64 => {
            Part::Signed(i64::try_from(value).map_err(|_| ContractError::Limit)?)
        }
        Kind::U32 | Kind::U64 => Part::Unsigned(value),
        _ => return Err(ContractError::Value),
    };
    Ok(Assigned { field, part })
}

impl Pending<'_, '_> {
    pub(super) fn record<'a, O: Operation>(
        &'a self,
        selection: &Record<'a, O>,
    ) -> Result<Record<'a, O>> {
        let mut record = Record::empty();
        let count = selection
            .values
            .len()
            .checked_add(2)
            .ok_or(ContractError::Limit)?;
        record
            .values
            .try_reserve_exact(count)
            .map_err(|_| ContractError::Allocation)?;
        for entry in &selection.values {
            record.values.push(filter(entry)?);
        }
        let (name, size) = match self {
            Self::Numbered(request) => {
                record
                    .values
                    .push(number::<O>("page", request.page().get())?);
                request.size()
            }
            Self::Cursor(request) => {
                if let Some(value) = request.query_value().map_err(|_| ContractError::Value)? {
                    record.values.push(Assigned {
                        field: member::<O>("page_token")?,
                        part: Part::Text(value),
                    });
                }
                ("page_size", request.size())
            }
        };
        record.values.push(number::<O>(name, size.into())?);
        Ok(record)
    }
}
