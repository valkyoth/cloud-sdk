use super::*;

/// Container-only settings. The review does not hold environment or registry credentials.
#[derive(Clone, Copy, Default)]
pub struct ContainerPolicy<'a> {
    /// Explicit registry reference and tag or digest.
    pub image: Option<&'a str>,
    /// Exposure, network and scaling. Only beta accepts MB memory and HTTP option.
    pub settings: Policy<'a>,
    /// v1 memory in bytes.
    pub memory_bytes: Option<u64>,
    /// Exact CPU limit in the track's wire units.
    pub cpu: Option<u32>,
    /// Exact local storage in bytes on v1 or MB on beta.
    pub storage: Option<u64>,
    /// v1 HTTPS-only setting.
    pub https: Option<bool>,
    /// v1 private endpoint visibility across the VPC.
    pub private_endpoint: Option<bool>,
    /// v1 generated public endpoint visibility.
    pub default_public: Option<bool>,
}

/// HTTP delivery relative to the selected container. Never an arbitrary URL.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    /// Relative request path beginning with a slash.
    pub path: &'a str,
    /// Lower-case HTTP method.
    pub method: &'a str,
}

/// Reviewed v1 event source, excluding all private credentials.
#[derive(Clone, Copy)]
pub enum TriggerSource<'a> {
    /// Numeric UNIX schedule and timezone.
    Cron(&'a str, &'a str),
    /// Queue name and Scaleway Messaging region.
    Sqs(&'a str, Region),
    /// Literal subject and Scaleway Messaging region.
    Nats(&'a str, Region),
}

/// Typed v1 or v1beta1 container actions. The enclosing track is mandatory.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum ContainerChange<'a> {
    /// Namespace, name, deployment settings.
    Create(ResourceId<'a>, &'a str, &'a ContainerPolicy<'a>),
    /// Always rolls out a new deployment, including beta.
    Update(Workload<'a>, &'a ContainerPolicy<'a>),
    /// Separate rollout of an independently checked image.
    Rollout(Workload<'a>, &'a str),
    /// Remove one container after reviewing domains and dependent resources.
    Delete(Workload<'a>),
    /// v1 only: change binding metadata.
    UpdateDomain(ResourceId<'a>),
    /// v1: container, reviewed trigger name, destination and source.
    CreateTrigger(ResourceId<'a>, &'a str, Target<'a>, TriggerSource<'a>),
    /// v1: trigger ID, existing container, effective destination and source.
    /// No source-type migration.
    UpdateTrigger(
        ResourceId<'a>,
        ResourceId<'a>,
        Target<'a>,
        TriggerSource<'a>,
    ),
}
