use super::{Batch, Error, Signal};
use crate::{
    cost::CostApproval,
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
        Ok(Proposal {
            source: self.source,
            transport: self.transport,
            batch,
            policy,
        })
    }
}

/// A proposed billable mutation. Review the signal, source, counts and limits
/// before confirming. This value cannot be executed or cloned.
///
/// ```compile_fail
/// use cloud_sdk::{authentication::CredentialTimestamp, rate_limit::WallClockTimestamp,
///     transport::BlockingTransferExecutor};
/// use cloud_sdk_scaleway::{credentials::{CredentialSnapshot, ProductToken}, ingestion::Proposal};
/// fn unreviewed<T: BlockingTransferExecutor>(
///     proposal: Proposal<'_, T>, token: &CredentialSnapshot<'_, ProductToken>,
///     clock: impl FnOnce() -> (CredentialTimestamp, WallClockTimestamp),
/// ) {
///     let _ = proposal.execute_blocking(token, clock, &mut [0; 16]);
/// }
/// ```
#[must_use]
pub struct Proposal<'a, T: ?Sized> {
    pub(super) source: Source<'a>,
    pub(super) transport: &'a T,
    pub(super) batch: Batch,
    pub(super) policy: StreamPolicy,
}

impl<'a, T: ?Sized> Proposal<'a, T> {
    /// Source fixed for this attempt.
    #[must_use]
    pub const fn source(&self) -> Source<'a> {
        self.source
    }

    /// Batch metadata without access to the private payload.
    pub const fn batch(&self) -> &Batch {
        &self.batch
    }

    /// Direct upload with exact transmitted byte count.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.policy
    }

    /// Accept possible partial processing and consume one price review for this
    /// exact batch. Validity is checked at handoff, even after an async delay.
    pub fn confirm_mutation_and_cost(self, approval: CostApproval<'a>) -> Submission<'a, T> {
        Submission {
            proposal: self,
            approval,
        }
    }
}

/// One authorized attempt. Consumed on execution, even on local failure.
/// Dropping a pending request cannot roll back already delivered records.
#[must_use]
pub struct Submission<'a, T: ?Sized> {
    pub(super) proposal: Proposal<'a, T>,
    pub(super) approval: CostApproval<'a>,
}
