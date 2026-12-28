use super::*;

/// Explicit recurrence behavior, including unbounded queue or concurrency choices.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Overlap {
    /// Skip overlapping invocations.
    Forbid,
    /// Queue a single pending invocation.
    BufferOne,
    /// Accept an unbounded backlog after separate cost review.
    BufferAll,
    /// Authorize concurrent runs after separate cost review.
    AllowAll,
}

/// Complete cron decision for a definition.
#[derive(Clone, Copy)]
pub struct Schedule<'a> {
    /// Five-field numeric UNIX expression.
    pub expression: &'a str,
    /// Reviewed timezone database name.
    pub timezone: &'a str,
    /// Explicit overlap policy.
    pub overlap: Overlap,
}

/// Exact definition changes. Missing options do not authorize any replacement.
#[derive(Clone, Copy, Default)]
pub struct Settings<'a> {
    /// Protobuf duration; required on create.
    pub timeout: Option<&'a str>,
    /// Complete schedule when configuring recurrence.
    pub schedule: Option<Schedule<'a>>,
    /// Reviewed variable names in sorted wire order, never their values.
    pub variables: Option<&'a [&'a str]>,
}

/// A freshly checked current version, not a server-side precondition.
#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    /// Owning workflow.
    pub definition: ResourceId<'a>,
    /// Independently checked version.
    pub version: ResourceId<'a>,
}

/// Identity and current state of a single run.
#[derive(Clone, Copy)]
pub struct Run<'a> {
    /// Exact run to act on.
    pub id: ResourceId<'a>,
    /// Definition and version used at launch.
    pub source: Snapshot<'a>,
    /// Observed state including termination evidence.
    pub state: State,
    /// Whether this run exposes resolved task inputs.
    pub verbose: bool,
}

/// One reviewed Data Orchestrator v1alpha2 action.
/// DSL bytes are opaque remote instructions; review all their effects independently.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Action<'a> {
    /// Create a definition with an initial version.
    Create {
        /// Definition name.
        name: &'a str,
        /// Initial version name.
        version: &'a str,
        /// Independently reviewed complete DSL.
        dsl: &'a str,
        /// Explicit deadline, environment and recurrence.
        settings: Settings<'a>,
    },
    /// Edit settings on a known definition and current version.
    Update(Snapshot<'a>, Settings<'a>),
    /// Edit a version after confirming its owner and whether edits affect live runs.
    EditVersion {
        /// Version and independently checked owning definition.
        source: Snapshot<'a>,
        /// Whether this is the current selection.
        current: bool,
        /// Exact replacement DSL, or omission for metadata edits.
        dsl: Option<&'a str>,
    },
    /// Remove one definition after checking dependents, active runs and schedules.
    DeleteDefinition(ResourceId<'a>),
    /// One billable manual execution.
    Start {
        /// The API starts the selected version, not a version supplied on the wire.
        source: Snapshot<'a>,
        /// Omission, explicit suppression or explicit disclosure of resolved inputs.
        verbose: Option<bool>,
        /// Ordered contextual override names.
        variables: Option<&'a [&'a str]>,
    },
    /// Pause an active run.
    Pause(Run<'a>),
    /// Resume paused work, including any external effects.
    Resume(Run<'a>),
    /// Request termination. No promise that remote effects have stopped.
    Terminate(Run<'a>),
    /// Remove the record of a confirmed terminal run.
    DeleteRun(Run<'a>),
}
