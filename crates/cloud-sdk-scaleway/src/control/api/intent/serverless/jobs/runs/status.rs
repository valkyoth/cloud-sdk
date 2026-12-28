use super::*;
use crate::control::serverless_jobs::{v1alpha1::api as first, v1alpha2::api as second};

/// State as reported by a specific Jobs API, not an assertion of finality.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RunState {
    /// Alpha2 initialization.
    Initialized,
    /// Alpha2 validation complete.
    Validated,
    /// Waiting for an executor.
    Queued,
    /// Alpha1 scheduled work.
    Scheduled,
    /// Execution in progress.
    Running,
    /// Alpha2 provider retry, not a local replay.
    Retrying,
    /// Alpha2 interruption requested; execution can continue.
    Interrupting,
    /// Reported successful completion.
    Succeeded,
    /// Reported job failure.
    Failed,
    /// Alpha1 provider failure.
    InternalError,
    /// Alpha1 cancellation reported.
    Canceled,
    /// Alpha2 interruption reported.
    Interrupted,
    /// Pending interpretation or an unknown future state.
    Unknown,
}

/// Conservative single-run observation. No polling, restart or retry is implied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RunOutcome {
    /// Not enough terminal evidence, including pending cancellation or a future state.
    Unconfirmed,
    /// Reported success with termination and zero exit code.
    Succeeded,
    /// Reported failure with termination.
    Failed,
    /// Reported cancellation or interruption with termination.
    Canceled,
}

impl RunState {
    pub(super) fn parse(value: &str, track: Track) -> Self {
        match (value, track) {
            ("queued", _) => Self::Queued,
            ("running", _) => Self::Running,
            ("succeeded", _) => Self::Succeeded,
            ("failed", _) => Self::Failed,
            ("scheduled", Track::JobsAlpha1) => Self::Scheduled,
            ("internal_error", Track::JobsAlpha1) => Self::InternalError,
            ("canceled", Track::JobsAlpha1) => Self::Canceled,
            ("initialized", Track::JobsAlpha2) => Self::Initialized,
            ("validated", Track::JobsAlpha2) => Self::Validated,
            ("retrying", Track::JobsAlpha2) => Self::Retrying,
            ("interrupting", Track::JobsAlpha2) => Self::Interrupting,
            ("interrupted", Track::JobsAlpha2) => Self::Interrupted,
            _ => Self::Unknown,
        }
    }

    pub(super) fn can_stop(self, track: Track) -> bool {
        match self {
            Self::Queued | Self::Running => true,
            Self::Scheduled => track == Track::JobsAlpha1,
            Self::Initialized | Self::Validated | Self::Retrying => track == Track::JobsAlpha2,
            _ => false,
        }
    }
}

macro_rules! observation {
    ($model:ty,$track:expr) => {
        impl View<'_, $model> {
            /// Inspect this run's version-specific state. Unknown values never authorize a stop.
            pub fn run_state(&self) -> Result<RunState> {
                self.get(<$model>::STATE)?
                    .required()?
                    .inspect(|v| RunState::parse(v, $track))
            }

            /// Observe terminal evidence, not just HTTP acknowledgment of a cancellation.
            pub fn run_outcome(&self) -> Result<RunOutcome> {
                if !matches!(self.get(<$model>::TERMINATED_AT)?, Presence::Value(_)) {
                    return Ok(RunOutcome::Unconfirmed);
                }
                Ok(match self.run_state()? {
                    RunState::Succeeded
                        if matches!(self.get(<$model>::EXIT_CODE)?, Presence::Value(0)) =>
                    {
                        RunOutcome::Succeeded
                    }
                    RunState::Failed | RunState::InternalError => RunOutcome::Failed,
                    RunState::Canceled | RunState::Interrupted => RunOutcome::Canceled,
                    _ => RunOutcome::Unconfirmed,
                })
            }
        }
    };
}

observation!(first::JobRun, Track::JobsAlpha1);
observation!(second::JobRun, Track::JobsAlpha2);
