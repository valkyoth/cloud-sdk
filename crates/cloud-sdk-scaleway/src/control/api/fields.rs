use super::input::Input;
use super::*;
use alloc::vec::Vec;
use core::marker::PhantomData;

mod sealed {
    pub trait Tag {}
}

// Private module and constructor: callers cannot manufacture a checked view of
// an arbitrary JSON value, or convert an input outside its allocation budget.
pub struct Checked(pub(super) ());
pub struct Budget(pub(super) usize);

impl Budget {
    fn reserve(&mut self, n: usize) -> Result<()> {
        self.0 = self.0.checked_sub(n).ok_or(ContractError::Limit)?;
        Ok(())
    }
}

/// Marker types define the Rust input and checked response view for each property.
/// They are sealed: a consumer cannot add a serializer or invoke an unbound route.
pub trait DataType: sealed::Tag + 'static {
    /// Caller-owned value, borrowed until preparation finishes.
    type Input<'a>: Copy;
    /// Read-only value or view tied to a validated response.
    type Output<'a>;
    #[doc(hidden)]
    fn convert<'a>(_: &mut Budget, value: Self::Input<'a>) -> Result<Input<'a>>;
    #[doc(hidden)]
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>>;
}

/// A schema-defined property, specific to its owner and wire type.
pub struct Field<M: Model, T: DataType> {
    pub(super) member: &'static Member,
    marker: PhantomData<fn() -> (M, T)>,
}

// Only the schema reference is copied, not the model or its field value.
impl<M: Model, T: DataType> Copy for Field<M, T> {}

impl<M: Model, T: DataType> Clone for Field<M, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M: Model, T: DataType> Field<M, T> {
    pub(super) const fn new(member: &'static Member) -> Self {
        Self {
            member,
            marker: PhantomData,
        }
    }

    /// The original upstream spelling, not a percent-encoded name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.member.name
    }

    /// True for a nullable JSON member. Omit an unset query parameter instead.
    #[must_use]
    pub const fn nullable(&self) -> bool {
        matches!(self.member.location, schema::Location::Body) && self.member.rule.nullable
    }

    /// Enumerated spellings for a scalar, array item or dictionary value.
    /// An empty slice means the schema specifies no enum restriction.
    #[must_use]
    pub const fn choices(&self) -> &'static [&'static str] {
        let mut rule = &self.member.rule;
        while let schema::Kind::List(item) | schema::Kind::Map(item) = rule.kind {
            rule = item;
        }
        rule.choices
    }
}

/// A textual scalar, including enums. Unknown output spellings never become inputs implicitly.
pub enum Text {}
/// Exact bytes, encoded only when the field calls for Base64.
pub enum Bytes {}
/// A decimal number, retaining the original response spelling for inspection.
pub enum Decimal {}
/// A value inside one of the source-verified open metadata maps.
pub enum Structured {}
/// An exact pair of observation time and numeric sample.
pub enum Point {}
/// An object with the named source fields.
pub struct Object<M: Model>(PhantomData<M>);
/// A bounded list.
pub struct Array<T: DataType>(PhantomData<T>);
/// A bounded map, represented on input by unique key/value pairs.
pub struct Dictionary<T: DataType>(PhantomData<T>);
/// A nullable array item, distinct from an absent or null array property.
pub struct Item<T: DataType>(PhantomData<T>);

macro_rules! scalar {
    ($tag:ty, $input:ty, $output:ty, $make:expr, $read:expr) => {
        impl sealed::Tag for $tag {}
        impl DataType for $tag {
            type Input<'a> = $input;
            type Output<'a> = $output;
            fn convert<'a>(_: &mut Budget, value: Self::Input<'a>) -> Result<Input<'a>> {
                Ok(Input(($make)(value)))
            }
            fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
                ($read)(value)
            }
        }
    };
}

scalar!(Text, &'a str, Observed<'a>, Part::Text, Observed::text);
scalar!(Structured, &'a Value, &'a Value, Part::Structured, Ok);
impl sealed::Tag for Point {}
impl DataType for Point {
    type Input<'a> = core::convert::Infallible;
    type Output<'a> = Measurement<'a>;
    fn convert<'a>(_: &mut Budget, never: Self::Input<'a>) -> Result<Input<'a>> {
        match never {}
    }
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
        Measurement::read(value)
    }
}
scalar!(Bytes, &'a [u8], Observed<'a>, Part::Bytes, Observed::text);
scalar!(Decimal, f64, Observed<'a>, Part::Double, Observed::decimal);
scalar!(f32, f32, Observed<'a>, Part::Float, Observed::decimal);
scalar!(bool, bool, bool, Part::Bool, |v: &Value| Ok(v.boolean()?));
scalar!(u64, u64, u64, Part::Unsigned, validation::unsigned);
scalar!(u32, u32, u32, |v| Part::Unsigned(u64::from(v)), |v| {
    u32::try_from(validation::unsigned(v)?).map_err(|_| ContractError::Value)
});
scalar!(i64, i64, i64, Part::Signed, validation::signed);
scalar!(i32, i32, i32, |v| Part::Signed(i64::from(v)), |v| {
    i32::try_from(validation::signed(v)?).map_err(|_| ContractError::Value)
});

impl<M: Model> sealed::Tag for Object<M> {}
impl<M: Model> DataType for Object<M> {
    type Input<'a> = &'a Record<'a, M>;
    type Output<'a> = View<'a, M>;
    fn convert<'a>(_: &mut Budget, value: Self::Input<'a>) -> Result<Input<'a>> {
        Ok(Input(Part::Object(&value.values)))
    }
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
        View::new(value)
    }
}

impl<T: DataType> sealed::Tag for Array<T> {}
impl<T: DataType> DataType for Array<T> {
    type Input<'a> = &'a [T::Input<'a>];
    type Output<'a> = List<'a, T>;
    fn convert<'a>(budget: &mut Budget, values: Self::Input<'a>) -> Result<Input<'a>> {
        if values.len() > 8192 {
            return Err(ContractError::Limit);
        }
        budget.reserve(values.len())?;
        let mut out = Vec::new();
        out.try_reserve_exact(values.len())
            .map_err(|_| ContractError::Allocation)?;
        for item in values {
            out.push(T::convert(budget, *item)?.0);
        }
        Ok(Input(Part::Array(out)))
    }
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
        Ok(List::new(value.array()?))
    }
}

impl<T: DataType> sealed::Tag for Dictionary<T> {}
impl<T: DataType> DataType for Dictionary<T> {
    type Input<'a> = &'a [(&'a str, T::Input<'a>)];
    type Output<'a> = Entries<'a, T>;
    fn convert<'a>(budget: &mut Budget, values: Self::Input<'a>) -> Result<Input<'a>> {
        if values.len() > 512 {
            return Err(ContractError::Limit);
        }
        budget.reserve(values.len())?;
        let mut out = Vec::new();
        out.try_reserve_exact(values.len())
            .map_err(|_| ContractError::Allocation)?;
        for (key, value) in values {
            if key.is_empty() || key.len() > 1024 || key.contains(char::is_control) {
                return Err(ContractError::Value);
            }
            out.push((*key, T::convert(budget, *value)?.0));
        }
        out.sort_unstable_by_key(|(name, _)| *name);
        if out.windows(2).any(|p| matches!(p, [(x,_),(y,_)] if x == y)) {
            return Err(ContractError::Duplicate);
        }
        Ok(Input(Part::Map(out)))
    }
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
        Entries::new(value)
    }
}

impl<T: DataType> sealed::Tag for Item<T> {}
impl<T: DataType> DataType for Item<T> {
    type Input<'a> = Option<T::Input<'a>>;
    type Output<'a> = Option<T::Output<'a>>;
    fn convert<'a>(budget: &mut Budget, value: Self::Input<'a>) -> Result<Input<'a>> {
        value.map_or(Ok(Input(Part::Null)), |item| T::convert(budget, item))
    }
    fn observe(_: Checked, value: &Value) -> Result<Self::Output<'_>> {
        if value.kind() == crate::wire::json::Kind::Null {
            Ok(None)
        } else {
            T::observe(Checked(()), value).map(Some)
        }
    }
}
