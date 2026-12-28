use super::serverless::{RunOutcome, RunState};
use super::serverless_jobs::{v1alpha1::api as v1, v1alpha2::api as v2};
use super::*;
use crate::{
    control::{ControlClient, execute::WallClockTimestamp},
    identity::ResourceId,
    wire::scalar::Timestamp,
};
use cloud_sdk::action_polling::{
    ActionObserveError, ActionPollError, ActionPollLimits, ActionPollStep, ActionPoller,
    ActionUpdate, ExponentialBackoff, PollControl, PollRequestStep, ProgressObservation,
    ProgressPolicy, ProviderTimeObservation,
};
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
};
use cloud_sdk::rate_limit::RetryAfter;
use cloud_sdk::retry::{MonotonicDuration, MonotonicInstant};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified, DeliveryPhase};
use cloud_sdk_sanitization::sanitize_bytes;

mod step;

/// Bounded schedule for a job run. Use the same monotonic tick unit for all
/// durations and observations. A transport also needs its own request timeout.
#[derive(Clone, Copy, Debug)]
pub struct JobPolling {
    /// Time at which this workflow started.
    pub started: MonotonicInstant,
    /// Observation, delay and elapsed budgets.
    pub limits: ActionPollLimits,
    /// Never sleeps, retries or starts work.
    pub backoff: ExponentialBackoff,
}

/// One polling step. Only `Succeeded` confirms a completed run with exit code zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum JobObservation {
    /// Wait at least this long before asking again. An early call makes no request.
    Delay(MonotonicDuration),
    /// Completion timestamp and zero exit code on a successful run.
    Succeeded,
    /// Terminal job or provider failure.
    Failed,
    /// Confirmed cancellation or interruption on the provider.
    Canceled,
    /// Unknown state or insufficient completion evidence. Reconcile independently.
    Unconfirmed,
}

/// Single-step error. A rejected, cancelled or errored step ends the workflow.
#[non_exhaustive]
pub enum JobWatchError<E> {
    /// Local time or budget admission failed; no request was sent.
    Before(ActionPollError),
    /// Read preparation, transport or decoding error.
    Call(CallError<E>),
    /// Unexpected job identity or incompatible response.
    Identity(ContractError),
    /// Completion after the deadline or observation/delay budget exhausted.
    After(ActionPollError),
    /// A separate provider delay must be honored. Do not retry automatically.
    ProviderDelay(RetryAfter),
}

impl<E> fmt::Display for JobWatchError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Call(e) => e.fmt(out),
            Self::Before(e) | Self::After(e) => e.fmt(out),
            Self::Identity(_) => out.write_str("unexpected Scaleway job identity or state"),
            Self::ProviderDelay(_) => out.write_str("Scaleway job poll requires a provider delay"),
        }
    }
}
impl<E> fmt::Debug for JobWatchError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}
impl<E> core::error::Error for JobWatchError<E> {}
impl<E: DeliveryClassified> DeliveryClassified for JobWatchError<E> {
    fn delivery_phase(&self) -> DeliveryPhase {
        match self {
            Self::Before(_) => DeliveryPhase::NotSent,
            Self::Call(e) => e.delivery_phase(),
            Self::Identity(_) | Self::After(_) | Self::ProviderDelay(_) => {
                DeliveryPhase::ResponseStarted
            }
        }
    }
}

type Check<O> =
    fn(&ControlResponse<O>, ResourceId<'_>, Timestamp) -> Result<(RunState, RunOutcome)>;

/// Version-bound waiter for the Jobs `GetJobRun` read. Owns the typed request.
/// Does not acquire a clock, sleep, start work, restart work, or stop a remote job.
#[must_use]
pub struct JobWatch<'a, T, O: Operation> {
    client: &'a ControlClient<'a, T>,
    request: Record<'a, O>,
    intent: Intent<'a>,
    parent: ResourceId<'a>,
    created: Timestamp,
    poller: Option<ActionPoller>,
    backoff: ExponentialBackoff,
    check: Check<O>,
}
impl<T, O: Operation> fmt::Debug for JobWatch<'_, T, O> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("JobWatch([redacted])")
    }
}

macro_rules! watch {
    ($api:ident) => {
        impl<'a> Record<'a, $api::GetJobRun> {
            /// Watch an existing run. Pin its independently established definition
            /// ID and creation instant; a missing or changed timestamp fails closed.
            pub fn watch<'b, T: BoundTransport>(
                self,
                client: &'b ControlClient<'b, T>,
                intent: Intent<'b>,
                parent: ResourceId<'b>,
                created: Timestamp,
                polling: JobPolling,
            ) -> Result<JobWatch<'b, T, $api::GetJobRun>>
            where
                'a: 'b,
            {
                let _ = client.prepare(&self, intent)?;
                Ok(JobWatch {
                    client,
                    request: self,
                    intent,
                    parent,
                    created,
                    poller: Some(ActionPoller::new(
                        polling.limits,
                        ProgressPolicy::Nondecreasing,
                        polling.started,
                    )),
                    backoff: polling.backoff,
                    check: |response, parent, created| {
                        let job = response.data()?;
                        if !job
                            .get($api::JobRun::JOB_DEFINITION_ID)?
                            .required()?
                            .inspect(|id| id == parent.as_str())?
                            || job
                                .get($api::JobRun::CREATED_AT)?
                                .required()?
                                .inspect(Timestamp::parse)??
                                != created
                        {
                            return Err(ContractError::Scope);
                        }
                        Ok((job.run_state()?, job.run_outcome()?))
                    },
                })
            }
        }
    };
}
watch!(v1);
watch!(v2);

fn update(state: RunState, outcome: RunOutcome) -> ActionUpdate<JobObservation> {
    match outcome {
        RunOutcome::Succeeded => ActionUpdate::Success,
        RunOutcome::Failed => ActionUpdate::Failed(JobObservation::Failed),
        RunOutcome::Canceled => ActionUpdate::Failed(JobObservation::Canceled),
        RunOutcome::Unconfirmed => match state {
            RunState::Queued
            | RunState::Initialized
            | RunState::Validated
            | RunState::Scheduled
            | RunState::Running
            | RunState::Retrying
            | RunState::Interrupting => ActionUpdate::Running,
            _ => ActionUpdate::Failed(JobObservation::Unconfirmed),
        },
    }
}
