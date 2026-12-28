use cloud_sdk::{buffer::encode_snapshot_bounded, transport::MAX_ENDPOINT_HOST_BYTES};

use super::{Destination, EndpointError, GENERATIVE_HOST, Route, written};
use crate::identity::{AccountScope, BucketName, ProjectId, Region, ResourceId, ResourceName};

/// S3 address style and bucket binding. No automatic style switching.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3Address<'a> {
    /// Service root without a bucket, e.g. to list buckets.
    Regional,
    /// Bucket in the first path segment; supports dotted names.
    Path(BucketName<'a>),
    /// Bucket in exactly one additional DNS label.
    VirtualHosted(BucketName<'a>),
}

/// Cockpit data-plane namespace. Tokens cannot move between these audiences.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CockpitKind {
    /// Mimir.
    Metrics,
    /// Loki.
    Logs,
    /// Tempo.
    Traces,
    /// Prometheus alert manager; requires its own alert manager ID.
    AlertManager,
}

impl CockpitKind {
    /// Exact DNS label for this namespace.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Metrics => "metrics",
            Self::Logs => "logs",
            Self::Traces => "traces",
            Self::AlertManager => "alertmanager",
        }
    }
}

/// Distinct Generative API path modes. No implicit default-project fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenerativePath {
    /// The project UUID must appear before the version.
    Project,
    /// Explicit use of the credential's default project, including model discovery.
    /// The caller must know and bind the actual default project's ID.
    DefaultProject,
}

impl<'a> Destination<'a> {
    /// Derives an Object Storage origin for the exact bucket and region.
    ///
    /// Host scratch is used only for virtual hosting. Supply at least
    /// [`MAX_ENDPOINT_HOST_BYTES`] bytes to cover every accepted host.
    pub fn s3(
        project: ProjectId<'a>,
        region: Region,
        address: S3Address<'a>,
        host_scratch: &'a mut [u8],
    ) -> Result<Self, EndpointError> {
        let base = match region {
            Region::FrPar => "s3.fr-par.scw.cloud",
            Region::NlAms => "s3.nl-ams.scw.cloud",
            Region::PlWaw => "s3.pl-waw.scw.cloud",
            Region::ItMil => "s3.it-mil.scw.cloud",
        };
        let host = match address {
            S3Address::Regional | S3Address::Path(_) => base,
            S3Address::VirtualHosted(bucket) => {
                if bucket.as_str().contains('.') {
                    return Err(EndpointError::InvalidAddress);
                }
                labels(&[bucket.as_str(), base], host_scratch)?
            }
        };
        Self::official(
            Route::S3(region, address),
            AccountScope::Project(project),
            host,
        )
    }

    /// Selects the Queues data plane, never the MNQ management API.
    pub fn sqs(project: ProjectId<'a>, region: Region) -> Result<Self, EndpointError> {
        let host = match region {
            Region::FrPar => "sqs.mnq.fr-par.scaleway.com",
            Region::NlAms => "sqs.mnq.nl-ams.scaleway.com",
            Region::PlWaw | Region::ItMil => return Err(EndpointError::UnsupportedLocality),
        };
        Self::official(Route::Sqs(region), AccountScope::Project(project), host)
    }

    /// Selects the Topics and Events data plane, never a subscription endpoint.
    pub fn sns(project: ProjectId<'a>, region: Region) -> Result<Self, EndpointError> {
        let host = match region {
            Region::FrPar => "sns.mnq.fr-par.scaleway.com",
            Region::NlAms => "sns.mnq.nl-ams.scaleway.com",
            Region::PlWaw | Region::ItMil => return Err(EndpointError::UnsupportedLocality),
        };
        Self::official(Route::Sns(region), AccountScope::Project(project), host)
    }

    /// Selects a regional distribution server and one namespace.
    pub fn registry(
        project: ProjectId<'a>,
        region: Region,
        namespace: ResourceName<'a>,
    ) -> Result<Self, EndpointError> {
        let name = namespace.as_str();
        if name.len() > 255
            || !name.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
            })
            || !name.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !name.ends_with(|c: char| c.is_ascii_alphanumeric())
        {
            return Err(EndpointError::InvalidAddress);
        }
        let host = match region {
            Region::FrPar => "rg.fr-par.scw.cloud",
            Region::NlAms => "rg.nl-ams.scw.cloud",
            Region::PlWaw => "rg.pl-waw.scw.cloud",
            Region::ItMil => "rg.it-mil.scw.eu",
        };
        Self::official(
            Route::Registry(region, namespace),
            AccountScope::Project(project),
            host,
        )
    }

    /// Derives the exact data source or alert manager origin from trusted
    /// identifiers. Compare any returned base URL separately before use.
    pub fn cockpit(
        project: ProjectId<'a>,
        region: Region,
        kind: CockpitKind,
        id: ResourceId<'a>,
        host_scratch: &'a mut [u8],
    ) -> Result<Self, EndpointError> {
        match region {
            Region::ItMil => return Err(EndpointError::UnsupportedLocality),
            Region::FrPar | Region::NlAms | Region::PlWaw => {}
        }
        let host = labels(
            &[
                id.as_str(),
                kind.label(),
                "cockpit",
                region.as_str(),
                "scw.cloud",
            ],
            host_scratch,
        )?;
        Self::official(
            Route::Cockpit(region, kind, id),
            AccountScope::Project(project),
            host,
        )
    }

    /// Selects the serverless bearer origin, distinct from deployment control.
    pub fn generative(project: ProjectId<'a>, path: GenerativePath) -> Result<Self, EndpointError> {
        Self::official(
            Route::Generative(path),
            AccountScope::Project(project),
            GENERATIVE_HOST,
        )
    }
}

fn labels<'a>(parts: &[&str], output: &'a mut [u8]) -> Result<&'a str, EndpointError> {
    let len = encode_snapshot_bounded(
        parts,
        output,
        MAX_ENDPOINT_HOST_BYTES,
        EndpointError::Capacity,
        |labels, writer| {
            for label in labels {
                if !writer.is_empty() {
                    writer.byte(b'.')?;
                }
                writer.string(label)?;
            }
            Ok(())
        },
    )?;
    written(output, len)
}
