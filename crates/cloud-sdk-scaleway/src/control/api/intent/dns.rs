//! Global domain/v2beta1 DNS and Registrar operations, not a resolver.
use super::*;
use crate::identity::ResourceId;
use crate::wire::{json::Kind as Json, scalar::Timestamp};

mod admission;
mod contacts;
mod delegation;
mod dynamic;
mod handoff;
mod names;
mod offers;
mod orders;
mod records;
mod registrar;
mod results;
mod review;
mod tasks;
mod zones;

pub use offers::DnsOffer;
pub use review::{DnsChange, DnsEvidence, DnsReview};

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let (registrar, op) = admission::operation(s, spec)?;
    if spec.sensitive_read && !intent.sensitive {
        return Err(ContractError::Intent);
    }
    if !matches!(op, "ListTlds" | "SearchAvailableDomains") && s.account() == AccountScope::Unscoped
    {
        return Err(ContractError::Scope);
    }
    for field in s.fields {
        if field.field.location == Location::Path {
            let value = field.part.text()?;
            match field.field.name {
                "dns_zone" | "domain" | "name" => names::domain(value)?,
                "dns_zone_version_id" | "contact_id" => uuid(value)?,
                _ => return Err(ContractError::Route),
            }
        }
    }
    if spec.method == Method::Patch && Fields(s.fields).count() == 0 {
        return Err(ContractError::Missing);
    }
    if registrar {
        registrar::request(s, spec, op)
    } else {
        zones::request(s, spec, op)
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, v: &Value) -> Result<()> {
    let (registrar, op) = admission::operation(s, spec)?;
    handoff::protected(v, op)?;
    if let Some(page) = spec.pages {
        limit(v.required(page.name)?.array()?.len(), 100)?;
    }
    if registrar {
        results::check(s, op, v)
    } else {
        zones::response(s, op, v)
    }
}

fn consent(yes: bool) -> Result<()> {
    if !yes {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn limit(actual: usize, max: usize) -> Result<()> {
    if actual > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn nonempty(len: usize, max: usize) -> Result<()> {
    if len == 0 {
        return Err(ContractError::Missing);
    }
    limit(len, max)
}

fn uuid(text: &str) -> Result<()> {
    ResourceId::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn label(text: &str) -> Result<()> {
    bounded(text, 255)
}

fn bounded(text: &str, max: usize) -> Result<()> {
    limit(text.len(), max)?;
    if text.trim().is_empty() || text.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn prior<T>(items: &[T], i: usize) -> Result<&[T]> {
    items.get(..i).ok_or(ContractError::Limit)
}

fn distinct(items: &[Part<'_>], max: usize, check: fn(&str) -> Result<()>) -> Result<()> {
    nonempty(items.len(), max)?;
    for (i, item) in items.iter().enumerate() {
        let text = item.text()?;
        check(text)?;
        if prior(items, i)?.iter().any(|old| old.text() == Ok(text)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn present<'a>(item: &'a Value, name: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(name)?.filter(|x| x.kind() != Json::Null))
}

fn checked(value: &Value, check: fn(&str) -> Result<()>) -> Result<()> {
    value.with_text(check)?
}

fn same(a: &Value, b: &Value) -> Result<()> {
    a.with_text(|x| equal(b, x))?
}

fn unique(items: &[Value], current: &Value, field: &str) -> Result<()> {
    let id = current.required(field)?;
    for item in items {
        if same(item.required(field)?, id).is_ok() {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn ownership(s: Subject<'_>, item: &Value, org: bool) -> Result<()> {
    check_account(s.account(), item)?;
    checked(item.required("project_id")?, uuid)?;
    if org {
        checked(item.required("organization_id")?, uuid)?;
    }
    Ok(())
}

fn filtered(s: Subject<'_>) -> Result<()> {
    let key = if s.account().project().is_some() {
        "project_id"
    } else {
        "organization_id"
    };
    if s.query(key).is_none() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn path<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.path(key).ok_or(ContractError::Missing)?.text()
}

fn when(item: &Value, key: &str) -> Result<Option<Timestamp>> {
    present(item, key)?
        .map(|v| Ok(v.with_text(Timestamp::parse)??))
        .transpose()
}

fn entries(v: &Value, max: usize, mut check: impl FnMut(&str, &Value) -> Result<()>) -> Result<()> {
    let mut result = Ok(());
    let mut count = 0usize;
    v.visit_fields(|key, item| {
        count = count.saturating_add(1);
        if result.is_ok() {
            result = limit(count, max).and_then(|()| check(key, item));
        }
        Ok(())
    })?;
    result
}

#[derive(Clone, Copy)]
struct Fields<'a>(&'a [Assigned<'a>]);
impl<'a> Fields<'a> {
    fn count(self) -> usize {
        self.0
            .iter()
            .filter(|x| x.field.location == Location::Body)
            .count()
    }
    fn get(self, key: &str) -> Option<&'a Part<'a>> {
        input::find(self.0, Location::Body, key)
    }
    fn has(self, key: &str) -> bool {
        self.get(key).is_some()
    }
    fn need(self, key: &str) -> Result<&'a Part<'a>> {
        self.get(key).ok_or(ContractError::Missing)
    }
    fn text(self, key: &str) -> Result<&'a str> {
        self.need(key)?.text()
    }
    fn optional(self, key: &str) -> Result<Option<&'a str>> {
        self.get(key).map(Part::text).transpose()
    }
    fn boolean(self, key: &str) -> Result<Option<bool>> {
        match self.get(key) {
            Some(Part::Bool(value)) => Ok(Some(*value)),
            None => Ok(None),
            _ => Err(ContractError::Value),
        }
    }
    fn object(value: &'a Part<'a>) -> Result<Self> {
        if let Part::Object(fields) = value {
            Ok(Self(fields))
        } else {
            Err(ContractError::Value)
        }
    }
    fn child(self, key: &str) -> Result<Self> {
        Self::object(self.need(key)?)
    }
    fn array(value: &'a Part<'a>) -> Result<&'a [Part<'a>]> {
        if let Part::Array(items) = value {
            Ok(items)
        } else {
            Err(ContractError::Value)
        }
    }
    fn list(self, key: &str) -> Result<&'a [Part<'a>]> {
        Self::array(self.need(key)?)
    }
    fn number(self, key: &str) -> Result<u64> {
        if let Part::Unsigned(value) = self.need(key)? {
            Ok(*value)
        } else {
            Err(ContractError::Value)
        }
    }
    fn one(self, keys: &[&'static str]) -> Result<&'static str> {
        let mut chosen = keys.iter().copied().filter(|key| self.has(key));
        let key = chosen.next().ok_or(ContractError::Missing)?;
        if chosen.next().is_some() {
            return Err(ContractError::Combination);
        }
        Ok(key)
    }
}
