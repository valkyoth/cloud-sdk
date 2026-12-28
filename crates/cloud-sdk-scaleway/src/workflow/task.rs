use cloud_sdk::action_polling::{
    ActionObserveError, ActionPollError, ActionPollLimits, ActionPollStep, ActionPoller,
    ActionUpdate, ExponentialBackoff, PollControl, PollRequestStep, ProgressObservation,
    ProgressPolicy, ProviderTimeObservation,
};
use cloud_sdk::async_resource::{
    AsyncPollDisposition, AsyncResourceId, AsyncResourceStatus, AsyncResourceText,
    AsyncResourceTimestamp, AsyncResourceValidationError, AsyncTask, AsyncTaskError,
    MAX_ASYNC_ERRORS,
};
use cloud_sdk::rate_limit::RateLimit;
use cloud_sdk::retry::{MonotonicDuration, MonotonicInstant};
use core::fmt;

use super::WorkflowKey;

/// Exact identity of one remote task, including its originating workflow.
/// Links returned by a provider are never executable authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TaskKey<'a> {
    workflow: WorkflowKey<'a>,
    id: AsyncResourceId<'a>,
    kind: AsyncResourceText<'a>,
    created: Option<AsyncResourceTimestamp<'a>>,
}

impl<'a> TaskKey<'a> {
    /// Binds the exact ID and kind when the API does not expose creation time.
    #[must_use]
    pub const fn new(
        workflow: WorkflowKey<'a>,
        id: AsyncResourceId<'a>,
        kind: AsyncResourceText<'a>,
    ) -> Self {
        Self {
            workflow,
            id,
            kind,
            created: None,
        }
    }

    /// Retains the validated creation timestamp to detect reused task IDs.
    #[must_use]
    pub const fn from_task(workflow: WorkflowKey<'a>, task: &AsyncTask<'a>) -> Self {
        Self {
            workflow,
            id: task.id(),
            kind: task.kind(),
            created: Some(task.created_at()),
        }
    }
}

/// Provider status mapping for operations without a complete core task.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskState {
    /// A known status with the corresponding neutral meaning.
    Known(AsyncResourceStatus),
    /// A remote cancellation, distinct from stopping the local waiter.
    Cancelled,
    /// Unknown provider status. It never indicates success or authorizes work.
    Unknown,
}

/// Reasons for stopping without declaring success. Error messages remain
/// borrowed and redacted. Waiting for input is not a remote failure.
#[derive(Clone, Copy, Debug)]
pub enum TaskStop<'a> {
    /// Provider-reported failure, possibly without error details.
    Failed(&'a [AsyncTaskError<'a>]),
    /// A success label conflicts with errors or unfinished progress steps.
    ContradictorySuccess(&'a [AsyncTaskError<'a>]),
    /// Further action requires human or application input.
    WaitingForInput,
    /// Remote task was cancelled.
    Cancelled,
    /// A new or unrecognized state requires explicit investigation.
    Unknown,
}

/// Borrowed task evidence from a single checked poll response.
pub struct TaskObservation<'a> {
    key: TaskKey<'a>,
    update: ActionUpdate<TaskStop<'a>>,
    progress: ProgressObservation,
    rate: Option<RateLimit>,
    time: ProviderTimeObservation,
}

impl<'a> TaskObservation<'a> {
    /// Uses the neutral task's validated timestamps, errors and disposition.
    #[must_use]
    pub fn from_task(workflow: WorkflowKey<'a>, task: &AsyncTask<'a>) -> Self {
        let update = match task.poll_disposition() {
            AsyncPollDisposition::Update(ActionUpdate::Running) => ActionUpdate::Running,
            AsyncPollDisposition::Update(ActionUpdate::Success)
                if task
                    .progress()
                    .iter()
                    .all(|step| step.status() == AsyncResourceStatus::Succeeded) =>
            {
                ActionUpdate::Success
            }
            AsyncPollDisposition::Update(ActionUpdate::Success)
            | AsyncPollDisposition::ContradictorySuccess(_) => {
                ActionUpdate::Failed(TaskStop::ContradictorySuccess(task.errors()))
            }
            AsyncPollDisposition::Update(ActionUpdate::Failed(errors)) => {
                ActionUpdate::Failed(TaskStop::Failed(errors))
            }
            AsyncPollDisposition::WaitingForInput => {
                ActionUpdate::Failed(TaskStop::WaitingForInput)
            }
        };
        Self::observation(TaskKey::from_task(workflow, task), update)
    }

    /// Maps a timestamp-free response without fabricating a full task.
    /// Construct the supplied key from the actual response identity.
    pub fn new(
        key: TaskKey<'a>,
        state: TaskState,
        errors: &'a [AsyncTaskError<'a>],
    ) -> Result<Self, AsyncResourceValidationError> {
        if errors.len() > MAX_ASYNC_ERRORS {
            return Err(AsyncResourceValidationError::TooManyErrors);
        }
        let update = match state {
            TaskState::Known(AsyncResourceStatus::Succeeded) if errors.is_empty() => {
                ActionUpdate::Success
            }
            TaskState::Known(AsyncResourceStatus::Succeeded) => {
                ActionUpdate::Failed(TaskStop::ContradictorySuccess(errors))
            }
            TaskState::Known(AsyncResourceStatus::Failed) => {
                ActionUpdate::Failed(TaskStop::Failed(errors))
            }
            TaskState::Known(AsyncResourceStatus::WaitingForInput) => {
                ActionUpdate::Failed(TaskStop::WaitingForInput)
            }
            TaskState::Known(
                AsyncResourceStatus::Pending
                | AsyncResourceStatus::Running
                | AsyncResourceStatus::Scheduled,
            ) => ActionUpdate::Running,
            TaskState::Cancelled => ActionUpdate::Failed(TaskStop::Cancelled),
            TaskState::Unknown => ActionUpdate::Failed(TaskStop::Unknown),
        };
        Ok(Self::observation(key, update))
    }

    fn observation(key: TaskKey<'a>, update: ActionUpdate<TaskStop<'a>>) -> Self {
        Self {
            key,
            update,
            progress: ProgressObservation::Unavailable,
            rate: None,
            time: ProviderTimeObservation::default(),
        }
    }

    /// Adds the source-defined percentage, if available.
    #[must_use]
    pub const fn with_progress(mut self, progress: ProgressObservation) -> Self {
        self.progress = progress;
        self
    }

    /// Passes checked provider metadata to the neutral polling backoff.
    #[must_use]
    pub const fn with_metadata(
        mut self,
        rate: Option<RateLimit>,
        time: ProviderTimeObservation,
    ) -> Self {
        self.rate = rate;
        self.time = time;
        self
    }
}

/// Failure to admit a poll or associate a response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WaitError {
    /// Origin, scope, invocation or task identity mismatch.
    WrongTask,
    /// Invalid ordering, progress, time or budget.
    Poll(ActionPollError),
}

impl fmt::Display for WaitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongTask => f.write_str("Scaleway task identity mismatch"),
            Self::Poll(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for WaitError {}

/// A bounded, single-task waiter. This does not read clocks, sleep, fetch a
/// polling link or cancel the provider task. Use the same monotonic tick unit
/// throughout (milliseconds alongside the provider's rate gates).
pub struct TaskWaiter<'a> {
    key: TaskKey<'a>,
    poller: ActionPoller,
    backoff: ExponentialBackoff,
}

impl<'a> TaskWaiter<'a> {
    /// Starts local observation with caller-selected budgets and backoff.
    #[must_use]
    pub const fn new(
        key: TaskKey<'a>,
        limits: ActionPollLimits,
        progress: ProgressPolicy,
        started: MonotonicInstant,
        backoff: ExponentialBackoff,
    ) -> Self {
        Self {
            key,
            poller: ActionPoller::new(limits, progress, started),
            backoff,
        }
    }

    /// Admits a poll only at the expected identity and time. Only
    /// [`PollRequestStep::Request`] permits the caller to prepare a poll.
    pub fn next_request(
        &mut self,
        key: TaskKey<'_>,
        now: MonotonicInstant,
    ) -> Result<PollRequestStep, WaitError> {
        if self.key != key {
            return Err(WaitError::WrongTask);
        }
        self.poller
            .next_request(PollControl::Continue, now)
            .map_err(WaitError::Poll)
    }

    /// Cancels pending or delayed local work. Timeout takes precedence.
    pub fn cancel(&mut self, now: MonotonicInstant) -> Result<PollRequestStep, WaitError> {
        self.poller
            .next_request(PollControl::Cancel, now)
            .map_err(WaitError::Poll)
    }

    /// Accepts one matching response. Only [`ActionPollStep::Complete`] is
    /// success; all other terminal outcomes need explicit handling.
    pub fn observe<'o>(
        &mut self,
        observation: TaskObservation<'o>,
        now: MonotonicInstant,
    ) -> Result<ActionPollStep<TaskStop<'o>>, WaitError> {
        if observation.key != self.key {
            let _ = self.cancel(now);
            return Err(WaitError::WrongTask);
        }
        // The neutral backoff validates progress only for running updates.
        // Malformed terminal evidence must not turn into a successful wait.
        if !matches!(observation.update, ActionUpdate::Running)
            && matches!(
                observation.progress,
                ProgressObservation::Percent(101..) | ProgressObservation::Reset(101..)
            )
        {
            let _ = self.cancel(now);
            return Err(WaitError::Poll(ActionPollError::InvalidProgress));
        }
        self.poller
            .observe(
                observation.update,
                observation.progress,
                observation.rate,
                observation.time,
                now,
                &mut self.backoff,
            )
            .map_err(|error| match error {
                ActionObserveError::Driver(error) => WaitError::Poll(error),
                ActionObserveError::Backoff(never) => match never {},
            })
    }

    /// Returns observations processed by the neutral polling driver.
    #[must_use]
    pub const fn observations(&self) -> u32 {
        self.poller.observations()
    }

    /// Returns total scheduled delay, excluding the caller's own work.
    #[must_use]
    pub const fn cumulative_delay(&self) -> MonotonicDuration {
        self.poller.cumulative_delay()
    }

    /// Reports whether no further polls are possible, regardless of outcome.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        self.poller.is_terminal()
    }
}
