use super::*;
use crate::endpoint::S3Address;

/// Wire family and release track. A decision is not portable across versions.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Track {
    /// Functions v1beta1.
    FunctionsBeta1,
    /// Containers v1beta1.
    ContainersBeta1,
    /// Containers v1.
    ContainersV1,
    /// Jobs v1alpha1 with nested secret routes.
    JobsAlpha1,
    /// Jobs v1alpha2 with independent secret and trigger routes.
    JobsAlpha2,
}

/// Borrowed evidence; the default permits no changes.
#[derive(Clone, Copy, Default)]
pub struct ServerlessReview<'a> {
    pub(super) binding: Option<(ProjectId<'a>, Region, Track, &'a Change<'a>)>,
}

impl<'a> Intent<'a> {
    /// Bind one reviewed operation to the project, region and track. Replaces prior approval.
    /// Requires a separate exact-wire execution decision and fresh remote-state checks.
    pub const fn serverless(
        mut self,
        project: ProjectId<'a>,
        region: Region,
        track: Track,
        change: &'a Change<'a>,
    ) -> Self {
        self.approval = Approval::Serverless(ServerlessReview {
            binding: Some((project, region, track, change)),
        });
        self
    }
}

/// A protected variable's name and action, never its secret contents.
#[derive(Clone, Copy)]
pub enum SecretEdit<'a> {
    /// Insert or replace a value.
    Set(&'a str),
    /// Remove by key only. Null and empty values are not removals.
    Remove(&'a str),
    /// Explicit empty protected map replacement (Containers v1 only).
    ClearMap,
}

/// Exact environment key evidence. Review all values privately on the prepared request.
#[derive(Clone, Copy, Default)]
pub struct Environment<'a> {
    /// Ordered plain variable names; `Some(&[])` explicitly clears a map.
    pub plain: Option<&'a [&'a str]>,
    /// Ordered protected key edits.
    pub secrets: &'a [SecretEdit<'a>],
}

/// Scaling, exposure and network choices. Omitted settings are not wildcard approval.
#[derive(Clone, Copy, Default)]
pub struct Policy<'a> {
    /// Minimum replicas; zero authorizes scale-to-zero.
    pub minimum: Option<u32>,
    /// Maximum replicas.
    pub maximum: Option<u32>,
    /// Exact memory limit in MB.
    pub memory: Option<u32>,
    /// Exact processing deadline, as a protobuf duration.
    pub timeout: Option<&'a str>,
    /// Explicit private or public exposure.
    pub privacy: Option<&'a str>,
    /// Explicit HTTP enablement or redirection.
    pub http: Option<&'a str>,
    /// Private network attachment.
    pub network: Option<ResourceId<'a>>,
    /// Reviewed environment changes.
    pub environment: Environment<'a>,
}

/// Existing deployment, obtained from a recent independent observation.
#[derive(Clone, Copy)]
pub struct Workload<'a> {
    /// Exact workload.
    pub id: ResourceId<'a>,
    /// Owning namespace.
    pub namespace: ResourceId<'a>,
    /// Last checked status, not proof of server-side exclusion.
    pub state: Deployment,
}

/// Update redeployment behavior. An omitted flag can itself deploy a workload.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Redeploy {
    /// Rely on automatic deployment.
    Automatic,
    /// Explicit `true`.
    Now,
    /// Explicit `false`.
    StageOnly,
}

/// Legacy token recipient.
#[derive(Clone, Copy)]
pub enum Recipient<'a> {
    /// One workload only.
    Workload(ResourceId<'a>),
    /// All workloads in the specified namespace.
    Namespace(ResourceId<'a>),
}

/// Source of independently authorized trigger events.
#[derive(Clone, Copy)]
pub enum Events<'a> {
    /// Queue name and Messaging region, in this project.
    Queue(&'a str, Region),
    /// Literal subject, NATS account and Messaging region.
    Subject(&'a str, ResourceId<'a>, Region),
}

/// One reviewed operation, separate from the SDK's cost and destructive permit.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Change<'a> {
    /// Serverless Jobs change, including recurring and repeated execution.
    Job(JobChange<'a>),
    /// Container deployment or GA routing policy.
    Container(ContainerChange<'a>),
    /// Create a namespace with these shared environment keys.
    CreateNamespace(&'a str, Environment<'a>),
    /// Update the shared configuration of an independently verified namespace.
    UpdateNamespace(ResourceId<'a>, Deployment, Environment<'a>),
    /// Delete the namespace and its dependent resources after inventory review.
    DeleteNamespace(ResourceId<'a>, Deployment),
    /// Namespace, function name, runtime and settings.
    CreateFunction(ResourceId<'a>, &'a str, &'a str, Policy<'a>),
    /// Workload, redeployment choice and settings.
    UpdateFunction(Workload<'a>, Redeploy, Policy<'a>),
    /// Publish this function's separately verified code.
    DeployFunction(Workload<'a>),
    /// Remove this function after reviewing all triggers and domains.
    DeleteFunction(Workload<'a>),
    /// Obtain a protected upload URL for this function, archive size and approved storage origin.
    Upload(ResourceId<'a>, u64, S3Address<'a>),
    /// Obtain a protected download URL for this function and storage origin.
    Download(ResourceId<'a>, S3Address<'a>),
    /// Bind the exact hostname to this workload.
    CreateDomain(ResourceId<'a>, &'a str),
    /// Remove the observed binding.
    DeleteDomain(ResourceId<'a>),
    /// Schedule this workload under a reviewed recurring cost.
    CreateCron(ResourceId<'a>, &'a str),
    /// Cron ID, expected workload and optional replacement schedule.
    UpdateCron(ResourceId<'a>, ResourceId<'a>, Option<&'a str>),
    /// Stop future scheduled starts; not evidence of cancellation of an existing invocation.
    DeleteCron(ResourceId<'a>),
    /// Create a deprecated, explicitly expiring invocation token for this recipient.
    /// The timestamps are the independent review time and authorized expiry.
    CreateToken(Recipient<'a>, Timestamp, Timestamp),
    /// Revoke this exact token.
    DeleteToken(ResourceId<'a>),
    /// Workload and authorized source of recurring events.
    CreateTrigger(ResourceId<'a>, Events<'a>),
    /// Update this trigger's metadata.
    UpdateTrigger(ResourceId<'a>),
    /// Remove this trigger.
    DeleteTrigger(ResourceId<'a>),
}
