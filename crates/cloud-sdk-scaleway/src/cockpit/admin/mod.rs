use super::{
    Action, Error, Writer,
    types::{atom, input, label},
};
mod manager;
mod rules;
pub use manager::{Alert, AlertConfig, Manager, Matcher, Silence};
pub use rules::{Class, Rule, RuleGroup, Ruler, Rules};

/// Fixed key and value, never unquoted fragments of server configuration.
#[derive(Clone, Copy)]
pub struct Label<'a> {
    /// Label name.
    pub name: &'a str,
    /// Unescaped, bounded value.
    pub value: &'a str,
}

fn labels(out: &mut Writer<'_>, pairs: &[Label<'_>], max: usize) -> Result<(), Error> {
    if pairs.len() > max {
        return Err(Error::Limit);
    }
    out.byte(b'{')?;
    for (i, pair) in pairs.iter().enumerate() {
        label(pair.name)?;
        if pairs
            .get(..i)
            .is_some_and(|p| p.iter().any(|v| v.name == pair.name))
        {
            return Err(Error::Invalid);
        }
        if pair.value.len() > 2048 {
            return Err(Error::Limit);
        }
        if i != 0 {
            out.byte(b',')?;
        }
        out.json_string(pair.name)?;
        out.byte(b':')?;
        out.json_string(pair.value)?;
    }
    out.byte(b'}')
}
