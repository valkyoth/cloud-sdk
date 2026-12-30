use super::Error;
use crate::{
    endpoint::{CockpitKind, Destination},
    identity::{ProjectId, Region, ResourceId},
};
use alloc::string::String;
use cloud_sdk_sanitization::sanitize_string;
use core::fmt;

/// Independent, control-plane selection. A manager uses its own ID, not
/// the project's or a metrics source's ID. No user-provided origin.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Source<'a> {
    project: ProjectId<'a>,
    region: Region,
    kind: CockpitKind,
    id: ResourceId<'a>,
}

impl<'a> Source<'a> {
    /// Admit only the three regional Cockpit authorities in C6.
    pub fn new(
        project: ProjectId<'a>,
        region: Region,
        kind: CockpitKind,
        id: ResourceId<'a>,
    ) -> Result<Self, Error> {
        if project.as_str() == id.as_str() {
            return Err(Error::Scope);
        }
        let source = Self {
            project,
            region,
            kind,
            id,
        };
        source.destination(&mut [0; 253])?;
        Ok(source)
    }

    /// Build the exact C6 endpoint, e.g. for independent token issuance.
    pub fn destination<'b>(self, host: &'b mut [u8]) -> Result<Destination<'b>, Error>
    where
        'a: 'b,
    {
        Destination::cockpit(self.project, self.region, self.kind, self.id, host)
            .map_err(|_| Error::Scope)
    }

    /// Endpoint class, never inferred from caller query text.
    #[must_use]
    pub const fn kind(self) -> CockpitKind {
        self.kind
    }
}

impl fmt::Debug for Source<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Source")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Caller-selected ceilings. Empty or excessive settings are rejected; no
/// response is silently truncated to the selected number of entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds {
    /// Combined encoded target and body, up to 256 KiB. Targets also obey 8192.
    pub request_bytes: usize,
    /// Maximum body bytes, up to 8 MiB.
    pub response_bytes: usize,
    /// Maximum entries per listing, up to 5000.
    pub items: usize,
    /// Cumulative samples, log lines or spans per response, up to 8192.
    pub points: usize,
    /// Maximum selected time range in seconds, up to 30 days plus one hour.
    pub span_seconds: u64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            request_bytes: 65_536,
            response_bytes: 1_048_576,
            items: 1000,
            points: 5000,
            span_seconds: 86_400,
        }
    }
}

impl Bounds {
    pub(super) fn check(self) -> Result<(), Error> {
        if !(1..=262_144).contains(&self.request_bytes)
            || !(1..=8_388_608).contains(&self.response_bytes)
            || !(1..=5000).contains(&self.items)
            || !(1..=8192).contains(&self.points)
            || !(1..=2_595_600).contains(&self.span_seconds)
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
}

/// Owned sensitive response text. Never interpreted as a URL or command.
#[derive(Eq, PartialEq)]
pub struct Text(String);

impl Text {
    pub(super) fn with_capacity(capacity: usize) -> Result<Self, Error> {
        let mut value = String::new();
        value
            .try_reserve_exact(capacity)
            .map_err(|_| Error::Allocation)?;
        Ok(Self(value))
    }

    pub(super) fn append(&mut self, ch: char, max: usize) -> Result<(), Error> {
        // Reallocation would release the previous contents without sanitizing them.
        if self.0.len().saturating_add(ch.len_utf8()) > max.min(self.0.capacity()) {
            return Err(Error::Limit);
        }
        self.0.push(ch);
        Ok(())
    }

    pub(super) fn new(input: &str, max: usize) -> Result<Self, Error> {
        if input.len() > max {
            return Err(Error::Limit);
        }
        let mut value = Self::with_capacity(input.len())?;
        value.0.push_str(input);
        Ok(value)
    }

    /// Borrow protected text; the caller owns cleanup of any copy.
    pub fn with_text<T>(&self, inspect: impl FnOnce(&str) -> T) -> T {
        inspect(&self.0)
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        sanitize_string(&mut self.0);
    }
}

#[test]
fn protected_text_never_grows_past_its_reservation() -> Result<(), Error> {
    let mut text = Text::with_capacity(8)?;
    let capacity = text.0.capacity();
    for _ in 0..capacity {
        text.append('x', usize::MAX)?;
    }
    assert_eq!(text.append('y', usize::MAX), Err(Error::Limit));
    assert_eq!(text.0.capacity(), capacity);
    assert_eq!(text.0.len(), capacity);
    Ok(())
}

impl fmt::Debug for Text {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Text([redacted])")
    }
}

pub(super) fn atom(value: &str) -> Result<(), Error> {
    if value.is_empty()
        || value.len() > 128
        || matches!(value, "." | "..")
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub(super) fn label(value: &str) -> Result<(), Error> {
    if value.len() > 1024
        || !value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub(super) fn input(value: &str, max: usize) -> Result<(), Error> {
    if value.len() > max {
        return Err(Error::Limit);
    }
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(())
}
