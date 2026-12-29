use super::*;
use crate::wire::json::Kind;
use core::marker::PhantomData;

/// Distinguishes a missing member from an explicit null and a typed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence<T> {
    /// Not present in the returned object.
    Absent,
    /// Present as null.
    Null,
    /// Present as a non-null value.
    Value(T),
}

impl<T> Presence<T> {
    /// Require a non-null observation; never substitute a default.
    pub fn required(self) -> Result<T> {
        match self {
            Self::Value(value) => Ok(value),
            Self::Null | Self::Absent => Err(ContractError::Missing),
        }
    }
}

/// A scoped view of protected UTF-8 or decimal digits. Never a dispatch capability.
#[derive(Clone, Copy)]
pub struct Observed<'a>(&'a Value);

impl<'a> Observed<'a> {
    pub(super) fn text(value: &'a Value) -> Result<Self> {
        if value.kind() != Kind::Text {
            return Err(ContractError::Value);
        }
        Ok(Self(value))
    }
    pub(super) fn decimal(value: &'a Value) -> Result<Self> {
        if value.kind() != Kind::Number {
            return Err(ContractError::Value);
        }
        Ok(Self(value))
    }
    /// Inspect a value without copying. A returned URL remains untrusted data.
    pub fn inspect<R>(self, read: impl FnOnce(&str) -> R) -> Result<R> {
        match self.0.kind() {
            Kind::Text => Ok(self.0.with_text(read)?),
            Kind::Number => Ok(self.0.with_number(read)?),
            _ => Err(ContractError::Value),
        }
    }
}

impl fmt::Debug for Observed<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Observed([redacted])")
    }
}

/// A read-only view over a response object.
pub struct View<'a, M: Model> {
    data: &'a Value,
    marker: PhantomData<M>,
}

impl<'a, M: Model> View<'a, M> {
    pub(super) fn new(data: &'a Value) -> Result<Self> {
        if data.kind() != Kind::Object {
            return Err(ContractError::Value);
        }
        Ok(Self {
            data,
            marker: PhantomData,
        })
    }

    /// Access one typed field, preserving missing and null as distinct states.
    pub fn get<T: DataType>(&self, field: Field<M, T>) -> Result<Presence<T::Output<'a>>> {
        lookup::<T>(self.data, field.name())
    }
}

fn lookup<'a, T: DataType>(data: &'a Value, key: &str) -> Result<Presence<T::Output<'a>>> {
    match data.get(key)? {
        None => Ok(Presence::Absent),
        Some(v) if v.kind() == Kind::Null => Ok(Presence::Null),
        Some(v) => T::observe(fields::Checked(()), v).map(Presence::Value),
    }
}

/// Array items are observed in their original order.
pub struct List<'a, T: DataType>(&'a [Value], PhantomData<T>);

impl<'a, T: DataType> List<'a, T> {
    pub(super) fn new(data: &'a [Value]) -> Self {
        Self(data, PhantomData)
    }

    /// The actual number of returned items, not the provider total.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this returned collection is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Iterate over the checked values without allocating a second copy.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Result<T::Output<'a>>> + use<'a, T> {
        self.0
            .iter()
            .map(|item| T::observe(fields::Checked(()), item))
    }
}

/// An object keyed by dynamic user or service names.
pub struct Entries<'a, T: DataType>(&'a Value, PhantomData<T>);

impl<'a, T: DataType> Entries<'a, T> {
    pub(super) fn new(data: &'a Value) -> Result<Self> {
        if data.kind() != Kind::Object {
            return Err(ContractError::Value);
        }
        Ok(Self(data, PhantomData))
    }

    /// Look up an exact key without copying it or the value. As with
    /// [`View::get`], a missing key is distinct from an explicit null.
    pub fn get(&self, key: &str) -> Result<Presence<T::Output<'a>>> {
        lookup::<T>(self.0, key)
    }

    /// Visit every key and value in order, preserving scoped key access and errors.
    pub fn visit(&self, mut read: impl FnMut(&str, T::Output<'a>) -> Result<()>) -> Result<()> {
        visit(self.0, |name, value| {
            read(name, T::observe(fields::Checked(()), value)?)
        })
    }
}

pub(super) fn visit<'a>(
    data: &'a Value,
    mut f: impl FnMut(&str, &'a Value) -> Result<()>,
) -> Result<()> {
    let mut error = None;
    let processed = data.visit_fields(|name, v| {
        f(name, v).map_err(|e| {
            error = Some(e);
            crate::wire::CodecError::InvalidJson
        })
    });
    if let Some(error) = error {
        return Err(error);
    }
    Ok(processed?)
}
