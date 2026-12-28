use core::{fmt, str::FromStr};

use sha2::{Digest as _, Sha256};

use crate::{
    endpoint::Destination,
    identity::{ProjectId, Region, ResourceName},
};

use super::Error;

/// Exact project, regional registry and OCI repository (namespace included).
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Repository<'a> {
    destination: Destination<'a>,
    name: &'a str,
}

impl<'a> Repository<'a> {
    /// Binds a repository such as `my-namespace/team/image` to an official origin.
    /// The host and separating slash count towards the 255-byte name ceiling.
    pub fn new(project: ProjectId<'a>, region: Region, name: &'a str) -> Result<Self, Error> {
        if name.len() > 255 || !name.split('/').all(valid_component) {
            return Err(Error::Repository);
        }
        let (namespace, _) = name.split_once('/').ok_or(Error::Repository)?;
        let namespace = ResourceName::new(namespace).map_err(|_| Error::Repository)?;
        let destination =
            Destination::registry(project, region, namespace).map_err(|_| Error::Repository)?;
        if destination
            .identity()
            .host()
            .len()
            .saturating_add(name.len())
            >= 255
        {
            return Err(Error::Repository);
        }
        Ok(Self { destination, name })
    }

    /// Returns the namespace-qualified repository name, without an authority.
    #[must_use]
    pub const fn name(self) -> &'a str {
        self.name
    }

    /// Returns the independent origin and credential binding.
    #[must_use]
    pub const fn destination(self) -> Destination<'a> {
        self.destination
    }
}

impl fmt::Debug for Repository<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Repository([redacted])")
    }
}

// OCI name components allow exactly one dot, one or two underscores, or
// a run of dashes. Every separator must be surrounded by lowercase words.
fn valid_component(mut input: &str) -> bool {
    loop {
        let tail = input.trim_start_matches(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
        if tail.len() == input.len() {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        if tail.starts_with('-') {
            input = tail.trim_start_matches('-');
        } else if let Some(rest) = tail
            .strip_prefix("__")
            .or_else(|| tail.strip_prefix(['.', '_']))
        {
            input = rest;
        } else {
            return false;
        }
    }
}

/// A canonical OCI SHA-256 digest. Parsing rejects algorithm aliases and uppercase hex.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Digest([u8; 32]);

impl Digest {
    /// Computes the digest over the exact wire representation.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    pub(super) fn finish(hasher: Sha256) -> Self {
        Self(hasher.finalize().into())
    }

    pub(super) fn check(self, expected: Option<Self>) -> Result<(), Error> {
        if expected.is_some_and(|other| other != self) {
            return Err(Error::DigestMismatch);
        }
        Ok(())
    }

    pub(super) fn write_hex(self, f: &mut impl fmt::Write) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl FromStr for Digest {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let hex = value.strip_prefix("sha256:").ok_or(Error::InvalidDigest)?;
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(Error::InvalidDigest);
        }
        let mut bytes = [0; 32];
        for (pair, output) in hex.as_bytes().as_chunks::<2>().0.iter().zip(&mut bytes) {
            let pair = core::str::from_utf8(pair).map_err(|_| Error::InvalidDigest)?;
            *output = u8::from_str_radix(pair, 16).map_err(|_| Error::InvalidDigest)?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("sha256:")?;
        self.write_hex(f)
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Digest([redacted])")
    }
}

/// A validated tag or immutable digest, never an arbitrary path or URL.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Reference<'a>(ReferenceKind<'a>);

#[derive(Clone, Copy, Eq, PartialEq)]
enum ReferenceKind<'a> {
    Digest(Digest),
    Tag(&'a str),
}

impl<'a> Reference<'a> {
    /// Admits the case-sensitive OCI tag grammar, including a leading underscore.
    pub fn tag(tag: &'a str) -> Result<Self, Error> {
        if !(1..=128).contains(&tag.len())
            || tag.starts_with(['.', '-'])
            || !tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            return Err(Error::Reference);
        }
        Ok(Self(ReferenceKind::Tag(tag)))
    }

    /// Returns the pinned digest, or none for a mutable tag.
    #[must_use]
    pub fn digest(self) -> Option<Digest> {
        match self.0 {
            ReferenceKind::Digest(value) => Some(value),
            ReferenceKind::Tag(_) => None,
        }
    }
}

impl From<Digest> for Reference<'_> {
    fn from(value: Digest) -> Self {
        Self(ReferenceKind::Digest(value))
    }
}

impl fmt::Display for Reference<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ReferenceKind::Digest(digest) => digest.fmt(f),
            ReferenceKind::Tag(tag) => f.write_str(tag),
        }
    }
}

impl fmt::Debug for Reference<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reference([redacted])")
    }
}

/// Content identity and exact byte count, suitable for pre-authorizing an upload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Blob {
    /// SHA-256 of all bytes in order.
    pub digest: Digest,
    /// Size of the wire representation in bytes.
    pub size: u64,
}

impl Blob {
    /// Describes a complete in-memory blob.
    pub fn of(bytes: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            digest: Digest::of(bytes),
            size: u64::try_from(bytes.len()).map_err(|_| Error::Limit)?,
        })
    }
}
