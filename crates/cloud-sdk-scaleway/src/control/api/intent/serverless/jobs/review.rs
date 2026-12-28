use super::*;

/// A numeric UNIX schedule with an independently reviewed timezone.
#[derive(Clone, Copy)]
pub struct Schedule<'a> {
    /// Five space-separated fields.
    pub expression: &'a str,
    /// UTC or a reviewed timezone database name.
    pub timezone: &'a str,
}

/// Exact definition changes. Missing settings do not grant wildcard permission.
#[derive(Clone, Copy, Default)]
pub struct JobPolicy<'a> {
    /// CPU limit, in the selected track's wire units.
    pub cpu: Option<u32>,
    /// Memory in MiB.
    pub memory: Option<u32>,
    /// Local storage in MiB.
    pub storage: Option<u32>,
    /// Registry reference with an explicit tag or digest.
    pub image: Option<&'a str>,
    /// Execution timeout in protobuf duration form.
    pub timeout: Option<&'a str>,
    /// Plain environment keys in sorted wire order. An empty set can erase prior data.
    pub variables: Option<&'a [&'a str]>,
    /// Recurring execution on the definition itself.
    pub schedule: Option<Schedule<'a>>,
    /// Alpha2 provider retry budget. Not an SDK retry.
    pub retries: Option<u32>,
}

/// Destination of a Secret Manager reference, never a secret value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mount<'a> {
    /// Absolute, reviewed path inside the job.
    File(&'a str),
    /// Runtime environment variable name.
    Variable(&'a str),
}

/// Exact secret attachment. Review access and ownership independently.
#[derive(Clone, Copy)]
pub struct JobSecret<'a> {
    /// Secret Manager ID, distinct from the job-local attachment ID.
    pub manager: ResourceId<'a>,
    /// Pinned positive numeric version, not a mutable alias.
    pub version: &'a str,
    /// Destination of this attachment.
    pub mount: Mount<'a>,
}

/// Review one job management operation. Confirm all command and argument bytes separately.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum JobChange<'a> {
    /// Name and resource settings, including any recurring schedule.
    Create(&'a str, &'a JobPolicy<'a>),
    /// Existing definition and exact settings to replace.
    Update(ResourceId<'a>, &'a JobPolicy<'a>),
    /// Delete one definition after checking triggers, active runs and references.
    Delete(ResourceId<'a>),
    /// One dispatch of a bounded number of independent jobs.
    Start {
        /// Independently checked job definition.
        definition: ResourceId<'a>,
        /// Exact run count.
        replicas: u32,
        /// Previously observed provider retry budget per run (zero on alpha1).
        retries: u32,
        /// Ordered plain environment override keys.
        variables: Option<&'a [&'a str]>,
    },
    /// Request cancellation of a previously checked, active run.
    Stop {
        /// Independently checked definition.
        definition: ResourceId<'a>,
        /// Exact run ID.
        run: ResourceId<'a>,
        /// Recent observed state; not a lock or termination guarantee.
        observed: RunState,
    },
    /// Definition and complete ordered batch of Secret Manager references.
    Attach(ResourceId<'a>, &'a [JobSecret<'a>]),
    /// Definition ID, job-local attachment ID and effective reference after the patch.
    UpdateSecret(ResourceId<'a>, ResourceId<'a>, JobSecret<'a>),
    /// Definition ID and job-local attachment ID, not a Secret Manager deletion.
    Detach(ResourceId<'a>, ResourceId<'a>),
    /// Alpha2 definition, trigger name and recurring schedule.
    CreateTrigger(ResourceId<'a>, &'a str, Schedule<'a>),
    /// Alpha2 trigger ID, owning definition and effective recurring schedule.
    UpdateTrigger(ResourceId<'a>, ResourceId<'a>, Schedule<'a>),
    /// Remove one alpha2 trigger, not its previously launched jobs.
    DeleteTrigger(ResourceId<'a>),
}
