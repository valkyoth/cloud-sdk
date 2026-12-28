use super::*;
use alloc::vec::Vec;
use core::{fmt, marker::PhantomData};

/// Sealed conversion result; not a request serialization API.
pub struct Input<'a>(pub(super) Part<'a>);

pub(super) enum Part<'a> {
    Null,
    Text(&'a str),
    Bytes(&'a [u8]),
    Unsigned(u64),
    Signed(i64),
    Float(f32),
    Double(f64),
    Bool(bool),
    Structured(&'a Value),
    Object(&'a [Assigned<'a>]),
    Array(Vec<Part<'a>>),
    Map(Vec<(&'a str, Part<'a>)>),
}

impl<'a> Part<'a> {
    pub fn text(&self) -> Result<&'a str> {
        match self {
            Self::Text(value) => Ok(value),
            _ => Err(ContractError::Value),
        }
    }

    pub fn integer(&self) -> Result<i128> {
        match self {
            Self::Signed(value) => Ok(i128::from(*value)),
            Self::Unsigned(value) => Ok(i128::from(*value)),
            _ => Err(ContractError::Value),
        }
    }
}

pub(super) struct Assigned<'a> {
    pub field: &'static Member,
    pub part: Part<'a>,
}

pub(super) fn find<'b, 'a>(
    values: &'b [Assigned<'a>],
    location: schema::Location,
    name: &str,
) -> Option<&'b Part<'a>> {
    values
        .iter()
        .find(|f| f.field.location == location && f.field.name == name)
        .map(|pair| &pair.part)
}

/// A typed, borrowed request or nested object. Start with a generated constructor.
///
/// Values stay in caller storage. Reassigning even an identical value is an
/// error. Omit a field by not setting it; only explicitly nullable JSON
/// members can be cleared with [`with_null`](Self::with_null).
pub struct Record<'a, M: Model> {
    pub(super) values: Vec<Assigned<'a>>,
    marker: PhantomData<M>,
}

impl<M: Model> fmt::Debug for Record<'_, M> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Record([redacted])")
    }
}

impl<'a, M: Model> Record<'a, M> {
    pub(super) fn empty() -> Self {
        Self {
            values: Vec::new(),
            marker: PhantomData,
        }
    }

    /// Set a field of this model. Array and nested record arguments are borrowed.
    pub fn with<T: DataType>(self, field: Field<M, T>, value: T::Input<'a>) -> Result<Self> {
        self.assign(
            field.member,
            T::convert(&mut fields::Budget(16_384), value)?.0,
        )
    }

    /// Write an explicit JSON null, not an empty string, zero, false or absent field.
    pub fn with_null<T: DataType>(self, field: Field<M, T>) -> Result<Self> {
        if field.member.location != schema::Location::Body || !field.member.rule.nullable {
            return Err(ContractError::Value);
        }
        self.assign(field.member, Part::Null)
    }

    fn assign(mut self, field: &'static Member, part: Part<'a>) -> Result<Self> {
        if find(&self.values, field.location, field.name).is_some() {
            return Err(ContractError::Duplicate);
        }
        if field.location == schema::Location::Path
            && let Part::Text(value) = &part
        {
            if matches!(*value, "" | "." | "..") || value.contains(char::is_control) {
                return Err(ContractError::Value);
            }
            validation::text(&field.rule, value, true)?;
        }
        self.values
            .try_reserve(1)
            .map_err(|_| ContractError::Allocation)?;
        self.values.push(Assigned { field, part });
        Ok(self)
    }
}
