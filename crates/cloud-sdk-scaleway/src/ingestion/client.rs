use super::{Batch, Error, Signal};
use crate::{
    credentials::CredentialScope,
    endpoint::Destination,
    identity::{ProjectId, Region, ResourceId},
    progress::RateScope,
};
use cloud_sdk::{
    authentication::ScopeValue,
    transport::{
        BoundTransport, StreamFraming, StreamKind, StreamLimits, StreamPolicy, StreamSinkMode,
    },
};
use core::fmt;

/// One official regional Cockpit custom data source. No returned host, suffix,
/// tenant header, project-level legacy URL or service fallback is accepted.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Source<'a> {
    destination: Destination<'a>,
    signal: Signal,
    rate: RateScope<'a>,
}

impl<'a> Source<'a> {
    /// Assert that this identifier belongs to a writable custom data source
    /// in this project. The caller must establish that provenance and token
    /// permissions separately. Supply at least MAX_ENDPOINT_HOST_BYTES of host
    /// scratch to accommodate every supported identifier and region.
    pub fn custom(
        project: ProjectId<'a>,
        region: Region,
        signal: Signal,
        id: ResourceId<'a>,
        host: &'a mut [u8],
    ) -> Result<Self, Error> {
        let destination = Destination::cockpit(project, region, signal.kind(), id, host)
            .map_err(|_| Error::Binding)?;
        let rate = RateScope::new(
            destination.service(),
            ScopeValue::new(project.as_str()).map_err(|_| Error::Binding)?,
        )
        .with_partition(
            ScopeValue::new(destination.identity().host()).map_err(|_| Error::Binding)?,
        );
        Ok(Self {
            destination,
            signal,
            rate,
        })
    }

    /// The project-bound, regional official endpoint.
    #[must_use]
    pub const fn destination(self) -> Destination<'a> {
        self.destination
    }

    /// The only admitted telemetry signal.
    #[must_use]
    pub const fn signal(self) -> Signal {
        self.signal
    }

    /// Shared rate partition for this project and data-source origin.
    #[must_use]
    pub const fn rate_scope(self) -> RateScope<'a> {
        self.rate
    }

    /// Use at token assignment against an independently trusted source, not
    /// a target inferred from a pending request, response or collector input.
    pub fn credential_scope(self, audience: &'a mut [u8]) -> Result<CredentialScope<'a>, Error> {
        self.destination
            .authentication(audience)
            .map_err(|_| Error::Binding)?
            .credential_scope()
            .map_err(Error::Credential)
    }
}

impl fmt::Debug for Source<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Source([redacted])")
    }
}

/// A reusable client for exactly one custom data source and trusted executor.
pub struct Client<'a, T: ?Sized> {
    source: Source<'a>,
    transport: &'a T,
}

impl<'a, T: BoundTransport + ?Sized> Client<'a, T> {
    /// Validate the executor's HTTPS authority, port and base path.
    pub fn new(source: Source<'a>, transport: &'a T) -> Result<Self, Error> {
        source
            .destination
            .verify_transport(transport)
            .map_err(|_| Error::Binding)?;
        Ok(Self { source, transport })
    }

    /// Bind one validated batch to the exact source and stream budget.
    pub fn prepare(&self, batch: Batch, limits: StreamLimits) -> Result<Proposal<'a, T>, Error> {
        if self.source.signal != batch.format().operation().signal() {
            return Err(Error::Binding);
        }
        let length = u64::try_from(batch.wire_len()).map_err(|_| Error::Limit)?;
        let policy = StreamPolicy::new(
            StreamKind::FiniteUpload,
            StreamFraming::Declared(length),
            StreamSinkMode::Direct,
            limits,
        )
        .map_err(|_| Error::Limit)?;
        Ok(Proposal(Submission {
            source: self.source,
            transport: self.transport,
            batch,
            policy,
        }))
    }
}

/// A proposed billable mutation. Review the signal, source, counts and limits
/// before confirming. This value cannot be executed or cloned.
#[must_use]
pub struct Proposal<'a, T: ?Sized>(Submission<'a, T>);

impl<'a, T: ?Sized> Proposal<'a, T> {
    /// Source fixed for this attempt.
    #[must_use]
    pub const fn source(&self) -> Source<'a> {
        self.0.source
    }

    /// Batch metadata without access to the private payload.
    #[must_use]
    pub const fn batch(&self) -> &Batch {
        &self.0.batch
    }

    /// Direct upload with exact transmitted byte count.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.0.policy
    }

    /// Accept ingestion, potential partial processing and charges for this
    /// attempt only. This is not a token grant, spending cap or retry permit.
    pub fn confirm_mutation_and_cost(self) -> Submission<'a, T> {
        self.0
    }
}

/// One authorized attempt. Consumed on execution, even on local failure.
/// Dropping a pending request cannot roll back already delivered records.
#[must_use]
pub struct Submission<'a, T: ?Sized> {
    pub(super) source: Source<'a>,
    pub(super) transport: &'a T,
    pub(super) batch: Batch,
    pub(super) policy: StreamPolicy,
}
