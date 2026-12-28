// Input is emitted only by scripts/generate_scaleway_control.py. Every
// property is declared once and shared by the typed and erased interfaces.
macro_rules! model {
    ($name:ident, $doc:literal, $one:expr, $maybe:expr, $money:literal;
     $($prop:ident : $tag:ty = ($key:literal, $location:ident, $needed:literal, $rule:expr, $help:literal);)*) => {
        #[doc = $doc]
        pub enum $name {}
        impl $crate::control::api::Model for $name {}
        impl $crate::control::api::schema::Sealed for $name {
            fn definition() -> &'static $crate::control::api::Definition {
                &$crate::control::api::Definition {
                    fields: &[$(Self::$prop.member,)*],
                    exactly_one: $one, at_most_one: $maybe, money: $money,
                }
            }
        }
        impl $name {
            $(
                #[doc = $help]
                pub const $prop: $crate::control::api::Field<Self,$tag> =
                    $crate::control::api::Field::new(&$crate::control::api::Member {
                        name: $key, location: $crate::control::api::schema::Location::$location,
                        required: $needed, rule: $rule,
                    });
            )*
        }
    };
}

macro_rules! constructor {
    ($name:ident, $build:ident, $required:ident; $($arg:ident : $tag:ty = $prop:ident),+) => {
        #[doc=concat!("Mandatory fields for [`",stringify!($name),"`].")]
        pub struct $required<'a> {
            $(
                #[doc=concat!("See [`",stringify!($name),"::",stringify!($prop),"`].")]
                pub $arg: <$tag as $crate::control::api::DataType>::Input<'a>,
            )+
        }
        impl $name {
            /// Supply named mandatory fields, then use `with` for optional values.
            pub fn $build<'a>(required: $required<'a>)
                -> core::result::Result<$crate::control::api::Record<'a, Self>, $crate::control::api::ContractError>
            {
                let record = $crate::control::api::Record::empty();
                $(let record = record.with(Self::$prop, required.$arg)?;)+
                Ok(record)
            }
        }
    };
    ($name:ident, $build:ident; $($arg:ident : $tag:ty = $prop:ident),*) => {
        impl $name {
            /// Supply the mandatory fields, then use `with` for optional values.
            /// Full cross-field validation runs during request preparation.
            pub fn $build<'a>($($arg: <$tag as $crate::control::api::DataType>::Input<'a>),*)
                -> core::result::Result<$crate::control::api::Record<'a, Self>, $crate::control::api::ContractError>
            {
                let record = $crate::control::api::Record::empty();
                $(let record = record.with(Self::$prop, $arg)?;)*
                Ok(record)
            }
        }
    };
}

macro_rules! operation {
    ($name:ident => $response:ty, $spec:expr) => {
        impl $crate::control::api::schema::Source for $name {
            const SPEC: $crate::control::api::schema::Spec = $spec;
        }
        impl $crate::control::api::Operation for $name {
            type Output = $response;
            const ID: &'static str = <Self as $crate::control::api::schema::Source>::SPEC.key;
            const RISK: $crate::workflow::Risk =
                <Self as $crate::control::api::schema::Source>::SPEC.risk;
            const EXPERIMENTAL: bool =
                <Self as $crate::control::api::schema::Source>::SPEC.experimental;
            const DEPRECATED: bool =
                <Self as $crate::control::api::schema::Source>::SPEC.deprecated;
        }
    };
}

pub(super) use {constructor, model, operation};
