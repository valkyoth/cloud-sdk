use super::{Action, Error, Protected, Scope, copy, push, render};
use crate::wire::{Encoded, aws_query::Query};
use alloc::{string::String, vec::Vec};
use core::fmt;

pub(crate) fn key(args: fmt::Arguments<'_>) -> Result<String, Error> {
    render(args, 128)
}

enum Value<'a> {
    Input(&'a str),
    Generated(Protected),
}

pub(crate) struct Fields<'a> {
    pub scope: Scope,
    pub action: Action,
    pub wait: Option<u8>,
    values: Vec<(String, Value<'a>)>,
}

impl<'a> Fields<'a> {
    pub fn new(scope: Scope, action: Action) -> Self {
        Self {
            scope,
            action,
            wait: None,
            values: Vec::new(),
        }
    }

    pub fn add(&mut self, field: &str, value: &'a str) -> Result<(), Error> {
        push(&mut self.values, (copy(field)?, Value::Input(value)), 4096)
    }

    pub fn owned(&mut self, field: &str, value: Protected) -> Result<(), Error> {
        push(
            &mut self.values,
            (copy(field)?, Value::Generated(value)),
            4096,
        )
    }

    #[cfg(feature = "queues")]
    pub fn decimal(&mut self, field: &str, value: u32) -> Result<(), Error> {
        self.owned(
            field,
            Protected::from_owned(render(format_args!("{value}"), 10)?),
        )
    }

    #[cfg(feature = "topics")]
    pub fn flag(&mut self, field: &str, value: bool) -> Result<(), Error> {
        self.add(field, if value { "true" } else { "false" })
    }

    pub fn encode(mut self, output: &mut [u8]) -> Result<Encoded<'_>, Error> {
        self.values.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut pairs = Vec::new();
        pairs
            .try_reserve_exact(self.values.len())
            .map_err(|_| Error::Allocation)?;
        for (name, value) in &self.values {
            let text = match value {
                Value::Input(value) => *value,
                Value::Generated(generated) => generated.raw(),
            };
            pairs.push((name.as_str(), text));
        }
        let query = Query::new(
            self.action.service(),
            self.action.name(),
            &pairs,
            super::MAX_REQUEST_BYTES,
        )?;
        Ok(query.encode(output)?)
    }
}
