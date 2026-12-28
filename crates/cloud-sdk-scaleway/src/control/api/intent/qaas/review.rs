//! Exact caller-reviewed transport and independent resource evidence.
use super::*;
use crate::control::execute::{Approval as Charge, Decision, PlanCost, PlanError};
use crate::workflow::WorkflowError;

/// Explicit authorization category. No action implies a second action.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum QaasChange {
    /// Protected observation whose response omits scope or parent IDs.
    Inspect,
    /// Register the supplied opaque model.
    CreateModel,
    /// Start a session or request the reviewed booking slot.
    CreateSession,
    /// Submit the supplied opaque job to a running session.
    CreateJob,
    /// Submit a process to an independently checked application and platform.
    CreateProcess,
    /// Edit booking description only.
    UpdateBooking,
    /// Edit a session, including possible budget and termination changes.
    UpdateSession,
    /// Edit job metadata.
    UpdateJob,
    /// Edit process metadata.
    UpdateProcess,
    /// Request cancellation of an existing job.
    CancelJob,
    /// Request cancellation of a process, retaining intermediate results.
    CancelProcess,
    /// Terminate a session and cancel its jobs and bookings.
    TerminateSession,
    /// Permanently remove a terminal job.
    DeleteJob,
    /// Permanently remove a terminal process and its data.
    DeleteProcess,
    /// Permanently remove a stopped session, jobs and bookings.
    DeleteSession,
}

/// Identities checked independently in the same project as the review.
/// These facts are not inferred from a job payload, ACL or untrusted link.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum QaasEvidence<'a> {
    /// No extra identity.
    #[default]
    None,
    /// Independently checked catalog platform.
    Platform(ResourceId<'a>),
    /// Application checked for compatibility with the chosen platform.
    Compatibility {
        /// Approved application.
        application: ResourceId<'a>,
        /// Approved platform.
        platform: ResourceId<'a>,
    },
    /// Selected session and its platform.
    Session {
        /// Selected session.
        id: ResourceId<'a>,
        /// Associated platform.
        platform: ResourceId<'a>,
    },
    /// Selected job and its parent session.
    Job {
        /// Selected job.
        id: ResourceId<'a>,
        /// Associated session.
        session: ResourceId<'a>,
    },
    /// Selected process and its dependencies.
    Process {
        /// Selected process.
        id: ResourceId<'a>,
        /// Associated platform.
        platform: ResourceId<'a>,
        /// Associated application.
        application: ResourceId<'a>,
    },
    /// A booking verified in this project.
    Booking(ResourceId<'a>),
}

/// Caller-attested counts or the corresponding independent platform limits.
/// Opaque workload content is never inspected to derive these numbers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct QaasDimensions {
    /// Number of qubits.
    pub qubits: u32,
    /// Number of shots.
    pub shots: u32,
    /// Number of circuits.
    pub circuits: u32,
}

impl QaasDimensions {
    pub(super) fn check(self, maximum: Self) -> Result<()> {
        for (requested, available) in [
            (self.qubits, maximum.qubits),
            (self.shots, maximum.shots),
            (self.circuits, maximum.circuits),
        ] {
            if requested == 0 || requested > available {
                return Err(ContractError::Limit);
            }
        }
        Ok(())
    }
}

/// One borrowed, immutable operation approval. Default authorizes nothing.
/// Keep opaque fields in their original borrowed storage until dispatch ends.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct QaasReview<'a> {
    binding: Option<(AccountScope<'a>, QaasChange)>,
    operation: &'static str,
    expected: &'a [Assigned<'a>],
    pub(super) evidence: QaasEvidence<'a>,
    pub(super) state: Option<&'a str>,
    pub(super) model: Option<ResourceId<'a>>,
    capacity: Option<(ResourceId<'a>, QaasDimensions, QaasDimensions)>,
    pub(super) limit: Option<Duration>,
    pub(super) previous: Option<(Duration, Option<Duration>)>,
    pub(super) booking: Option<QaasBooking<'a>>,
    pub(super) dependents: bool,
    cost: Option<PlanCost>,
}

impl<'a> QaasReview<'a> {
    /// Bind account, operation and every reviewed field, including optional
    /// settings, explicit null, repeated filter order and opaque input.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        change: QaasChange,
        expected: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((account, change)),
            operation: O::ID,
            expected: &expected.values,
            ..Self::default()
        }
    }

    /// Supply independently verified resource and parent identifiers.
    pub const fn evidence(mut self, evidence: QaasEvidence<'a>) -> Self {
        self.evidence = evidence;
        self
    }

    /// Freshly observed status, or platform availability for new sessions
    /// and processes. A status is not a guarantee of continued availability.
    pub const fn state(mut self, state: &'a str) -> Self {
        self.state = Some(state);
        self
    }

    /// Approve the specific model, including an independently verified
    /// inherited session model when a job omits its own override.
    pub const fn model(mut self, id: ResourceId<'a>) -> Self {
        self.model = Some(id);
        self
    }

    /// Approve externally declared workload counts against observed limits.
    /// No inference, execution, or interpretation of the payload occurs.
    pub const fn capacity(
        mut self,
        platform: ResourceId<'a>,
        requested: QaasDimensions,
        maximum: QaasDimensions,
    ) -> Self {
        self.capacity = Some((platform, requested, maximum));
        self
    }

    /// Maximum authorized duration. For a job use at most the parent
    /// session's remaining time. For a booking also check the slot.
    pub const fn duration_limit(mut self, limit: Duration) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Existing settings immediately before a session PATCH.
    pub const fn previous_durations(mut self, maximum: Duration, idle: Option<Duration>) -> Self {
        self.previous = Some((maximum, idle));
        self
    }

    /// Independently reviewed booking constraints and quota availability.
    pub const fn booking(mut self, slot: QaasBooking<'a>) -> Self {
        self.booking = Some(slot);
        self
    }

    /// Explicitly include attached jobs and bookings when terminating or
    /// deleting a session, or all process data when deleting a process.
    pub const fn include_dependents(mut self) -> Self {
        self.dependents = true;
        self
    }

    /// Bind the independently observed whole cost and spending ceiling.
    /// The separate workflow decision must agree exactly.
    pub const fn priced(mut self, cost: PlanCost) -> Self {
        self.cost = Some(cost);
        self
    }

    pub(super) fn dimensions(&self, platform: ResourceId<'_>) -> Result<()> {
        let (id, requested, maximum) = self.capacity.ok_or(ContractError::Intent)?;
        scoped(id.as_str(), platform)?;
        requested.check(maximum)
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with one QaaS review.
    pub const fn review_qaas(mut self, review: &'a QaasReview<'a>) -> Self {
        self.approval = Approval::Qaas(review);
        self
    }
}

pub(super) fn current<'a>(s: Subject<'a>) -> Result<&'a QaasReview<'a>> {
    let Approval::Qaas(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(review)
}

pub(super) fn require<'a>(
    s: Subject<'a>,
    spec: &Spec,
    change: QaasChange,
) -> Result<&'a QaasReview<'a>> {
    let r = current(s)?;
    consent(
        r.binding == Some((s.account(), change))
            && spec.key == r.operation
            && fields(s.fields, r.expected)
            && r.cost.is_some()
                == matches!(
                    spec.risk,
                    Risk::BillableMutation | Risk::BillableDestructive
                ),
    )?;
    Ok(r)
}

fn fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|field| {
            input::find(expected, field.field.location, field.field.name)
                .is_some_and(|other| equal_part(field.field.name, &field.part, other))
        })
}

fn equal_part(key: &str, part: &Part<'_>, other: &Part<'_>) -> bool {
    match (part, other) {
        (Part::Text(a), Part::Text(b))
            if CONTENT.contains(&key) || matches!(key, "payload" | "parameters" | "input") =>
        {
            core::ptr::eq(*a, *b)
        }
        (Part::Text(a), Part::Text(b)) => a == b,
        (Part::Signed(a), Part::Signed(b)) => a == b,
        (Part::Unsigned(a), Part::Unsigned(b)) => a == b,
        (Part::Null, Part::Null) => true,
        (Part::Object(a), Part::Object(b)) => fields(a, b),
        (Part::Array(a), Part::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| equal_part(key, x, y))
        }
        _ => false,
    }
}

impl Subject<'_> {
    pub(in crate::control::api) fn check_qaas_cost(
        self,
        spec: &Spec,
        decision: &Decision<'_>,
    ) -> core::result::Result<(), PlanError> {
        if spec.owner != 70
            || !matches!(
                spec.risk,
                Risk::BillableMutation | Risk::BillableDestructive
            )
        {
            return Ok(());
        }
        let wrong = PlanError::Workflow(WorkflowError::WrongApproval);
        let (Approval::Qaas(review), Decision::Confirm { approval, .. }) =
            (self.intent.approval, decision)
        else {
            return Err(wrong);
        };
        match (spec.risk, approval) {
            (Risk::BillableMutation, Charge::BillableMutation(cost))
            | (Risk::BillableDestructive, Charge::BillableDestructive(cost))
                if review.cost == Some(*cost) =>
            {
                Ok(())
            }
            _ => Err(wrong),
        }
    }
}
