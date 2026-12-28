use super::{Error, copy};
use crate::{
    endpoint::Destination,
    identity::{MessagingArn, ProjectId, Region as Locality},
    wire::aws_query::Service,
};
use alloc::string::String;
use core::fmt;

/// Regional messaging endpoints. No caller-supplied hostname is accepted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Region {
    /// Paris.
    FrPar,
    /// Amsterdam.
    NlAms,
}

impl Region {
    /// Require one of the regions in both pinned messaging activation schemas.
    pub fn parse(name: &str) -> Result<Self, Error> {
        match name {
            "fr-par" => Ok(Self::FrPar),
            "nl-ams" => Ok(Self::NlAms),
            _ => Err(Error::Scope),
        }
    }

    /// Exact region for ARN matching and signing.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FrPar => "fr-par",
            Self::NlAms => "nl-ams",
        }
    }

    /// The fixed HTTPS authority, without port or path.
    #[must_use]
    pub const fn authority(self, service: Service) -> &'static str {
        match (self, service) {
            (Self::FrPar, Service::Sqs) => "sqs.mnq.fr-par.scaleway.com",
            (Self::NlAms, Service::Sqs) => "sqs.mnq.nl-ams.scaleway.com",
            (Self::FrPar, Service::Sns) => "sns.mnq.fr-par.scaleway.com",
            (Self::NlAms, Service::Sns) => "sns.mnq.nl-ams.scaleway.com",
        }
    }
}

/// One explicit project and region; not an authentication grant.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Scope {
    region: Region,
    project: [u8; 36],
}

impl Scope {
    /// Require a lowercase, non-nil, hyphenated project UUID.
    pub fn new(region: Region, project: &str) -> Result<Self, Error> {
        ProjectId::new(project).map_err(|_| Error::Scope)?;
        let project = project.as_bytes().try_into().map_err(|_| Error::Scope)?;
        Ok(Self { region, project })
    }

    /// Region used for every origin and identity comparison.
    #[must_use]
    pub const fn region(self) -> Region {
        self.region
    }

    /// Bare canonical project UUID.
    #[must_use]
    pub fn project(&self) -> &str {
        core::str::from_utf8(&self.project).unwrap_or_default()
    }

    /// Test an exact Scaleway AWS-compatible account identifier.
    #[must_use]
    pub fn owns(&self, owner: &str) -> bool {
        owner.strip_prefix("project-") == Some(self.project())
    }

    /// Resolve only the official regional destination for this credential family.
    pub fn destination(&self, service: Service) -> Result<Destination<'_>, Error> {
        let project = ProjectId::new(self.project()).map_err(|_| Error::Scope)?;
        let region = match self.region {
            Region::FrPar => Locality::FrPar,
            Region::NlAms => Locality::NlAms,
        };
        match service {
            Service::Sqs => Destination::sqs(project, region),
            Service::Sns => Destination::sns(project, region),
        }
        .map_err(|_| Error::Scope)
    }

    pub(crate) fn check(self, other: Self) -> Result<(), Error> {
        if self != other {
            return Err(Error::Scope);
        }
        Ok(())
    }
}

impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Scope([redacted])")
    }
}

pub(crate) fn valid_name(name: &str, max: usize) -> bool {
    let stem = name.strip_suffix(".fifo").unwrap_or(name);
    !stem.is_empty()
        && name.len() <= max
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// A queue ARN for dead-letter routing and topic subscriptions.
#[derive(Eq, PartialEq)]
pub struct QueueArn {
    scope: Scope,
    value: String,
}

impl QueueArn {
    /// Bind an exact `arn:scw:sqs:region:project-uuid:name` to this scope.
    pub fn parse(scope: Scope, value: &str) -> Result<Self, Error> {
        let arn = MessagingArn::parse(value).map_err(|_| Error::Scope)?;
        scope
            .destination(Service::Sqs)?
            .verify_messaging_scope(arn)
            .map_err(|_| Error::Scope)?;
        Ok(Self {
            scope,
            value: copy(value)?,
        })
    }

    /// Validated scope.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// Exact queue name.
    #[must_use]
    pub fn name(&self) -> &str {
        self.value.rsplit(':').next().unwrap_or_default()
    }

    /// Canonical ARN, never a request destination.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

impl fmt::Debug for QueueArn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueueArn([redacted])")
    }
}
