//! Explicit Unix-second intervals and typed query options.
use super::{
    Action, Bounds, Error, Via, Writer,
    types::{atom, input, label},
};
mod logs;
mod metrics;
mod traces;
pub use logs::{Direction, Logs};
pub use metrics::Metrics;
pub use traces::{TagScope, Traces};

/// Nonempty interval in Unix seconds. Loki wire clocks are nanoseconds.
/// Range queries require a nonzero step and an admitted point count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    /// Lower bound.
    pub start: u64,
    /// Upper bound. Loki stream entries use an exclusive upper bound.
    pub end: u64,
}

impl Span {
    fn check(self, bounds: Bounds) -> Result<u64, Error> {
        let span = self.end.checked_sub(self.start).ok_or(Error::Invalid)?;
        if span == 0 || self.end > u64::from(u32::MAX) {
            return Err(Error::Invalid);
        }
        if span > bounds.span_seconds {
            return Err(Error::Limit);
        }
        Ok(span)
    }

    fn emit(self, out: &mut Params<'_, '_>, nanos: bool) -> Result<(), Error> {
        self.check(out.bounds)?;
        out.number("start", timestamp(self.start, nanos)?)?;
        out.number("end", timestamp(self.end, nanos)?)
    }

    fn range(self, out: &mut Params<'_, '_>, step: u32, nanos: bool) -> Result<(), Error> {
        let length = self.check(out.bounds)?;
        let ticks = length.checked_div(u64::from(step)).ok_or(Error::Invalid)?;
        if ticks >= u64::try_from(out.bounds.points).map_err(|_| Error::Limit)? {
            return Err(Error::Limit);
        }
        self.emit(out, nanos)?;
        out.number("step", u64::from(step))
    }
}

fn timestamp(seconds: u64, nanos: bool) -> Result<u64, Error> {
    if seconds > u64::from(u32::MAX) {
        return Err(Error::Invalid);
    }
    seconds
        .checked_mul(if nanos { 1_000_000_000 } else { 1 })
        .ok_or(Error::Invalid)
}

pub(super) struct Params<'a, 'b> {
    out: &'a mut Writer<'b>,
    first: bool,
    via: Via,
    bounds: Bounds,
}

impl<'a, 'b> Params<'a, 'b> {
    pub(super) fn new(out: &'a mut Writer<'b>, via: Via, bounds: Bounds) -> Self {
        Self {
            out,
            first: true,
            via,
            bounds,
        }
    }

    fn start(&mut self, key: &str) -> Result<(), Error> {
        if self.first && self.via == Via::Get {
            self.out.byte(b'?')?;
        }
        self.out.query_separator(&mut self.first)?;
        self.component(key)?;
        self.out.byte(b'=')
    }

    fn component(&mut self, value: &str) -> Result<(), Error> {
        match self.via {
            Via::Get => self.out.percent_encoded(value),
            Via::Form => self.out.form_component(value),
        }
    }

    fn pair(&mut self, key: &str, value: &str) -> Result<(), Error> {
        input(value, 4096)?;
        self.start(key)?;
        self.component(value)
    }

    fn number(&mut self, key: &str, value: u64) -> Result<(), Error> {
        self.start(key)?;
        self.out.u64(value)
    }

    fn selectors(&mut self, values: &[&str], required: bool) -> Result<(), Error> {
        if values.len() > 16 || required && values.is_empty() {
            return Err(Error::Invalid);
        }
        for (i, s) in values.iter().enumerate() {
            if values.get(..i).is_some_and(|prev| prev.contains(s)) {
                return Err(Error::Invalid);
            }
            self.pair("match[]", s)?;
        }
        Ok(())
    }

    fn limit(&mut self, limit: u16) -> Result<(), Error> {
        if limit == 0 || usize::from(limit) > self.bounds.items {
            return Err(Error::Limit);
        }
        self.number("limit", u64::from(limit))
    }
}
