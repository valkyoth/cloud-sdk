use super::*;

/// Independent project-specific Edge approval. Default grants no authority.
#[derive(Clone, Copy, Default)]
pub struct EdgeReview<'a> {
    pub(super) evidence: Option<(ProjectId<'a>, &'a EdgeChange<'a>)>,
}

impl<'a> Intent<'a> {
    /// Confirm one reviewed Edge change. Replaces any prior product approval.
    ///
    /// Verify current ownership, stage readiness, network, plan, credentials and
    /// impact independently. A separate exact-wire execution permit is required.
    pub const fn edge(mut self, project: ProjectId<'a>, change: &'a EdgeChange<'a>) -> Self {
        self.approval = Approval::Edge(EdgeReview {
            evidence: Some((project, change)),
        });
        self
    }
}

/// A stage identifier with its position in the Edge graph.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgeStage<'a> {
    /// Source of the content.
    Backend(ResourceId<'a>),
    /// Shared cache.
    Cache(ResourceId<'a>),
    /// Domain endpoint.
    Dns(ResourceId<'a>),
    /// Ordered routing.
    Route(ResourceId<'a>),
    /// TLS termination.
    Tls(ResourceId<'a>),
    /// Web application firewall.
    Waf(ResourceId<'a>),
}

/// Verified Scaleway load balancer and frontend. Domain is data, never an SDK origin.
#[derive(Clone, Copy)]
pub struct EdgeBalancer<'a> {
    /// Reviewed load balancer.
    pub id: ResourceId<'a>,
    /// Exact zone.
    pub zone: Zone,
    /// Reviewed frontend.
    pub frontend: ResourceId<'a>,
    /// Whether the frontend accepts TLS.
    pub tls: bool,
    /// Optional host sent to the load balancer.
    pub domain: Option<&'a str>,
    /// Explicit WebSocket forwarding choice.
    pub websocket: bool,
    /// Only the experimental origin check can carry this private network.
    pub network: Option<ResourceId<'a>>,
}

/// The supported origins are references to Scaleway resources, not arbitrary URLs.
#[derive(Clone, Copy)]
pub enum EdgeOrigin<'a> {
    /// Bucket, region and explicit website-mode decision.
    Bucket(BucketName<'a>, Region, bool),
    /// Reviewed frontends in order and whether to use HTTP rather than TCP health checks.
    Balancers(&'a [EdgeBalancer<'a>], bool),
    /// Serverless container.
    Container(Region, ResourceId<'a>),
    /// Serverless function.
    Function(Region, ResourceId<'a>),
}

/// Reviewed certificate source. Never carries the certificate or a private key.
#[derive(Clone, Copy)]
pub enum EdgeCertificate<'a> {
    /// Authorize managed issuance.
    Managed,
    /// Explicit Secret Manager IDs and regions, in order.
    Secrets(&'a [(ResourceId<'a>, Region)]),
}

/// One reviewed stage configuration. Optional fields bind presence, not defaults.
#[derive(Clone, Copy)]
pub enum EdgeConfig<'a> {
    /// Select this exact origin.
    Backend(EdgeOrigin<'a>),
    /// Set cache lifetime and explicitly decide whether to cache cookie-bearing requests.
    Cache {
        /// Reviewed forward link.
        next: Option<EdgeStage<'a>>,
        /// Exact duration string.
        ttl: Option<&'a str>,
        /// Shared caching for requests with cookies.
        cookies: Option<bool>,
    },
    /// Publish or update a domain endpoint.
    Dns {
        /// Reviewed forward link.
        next: Option<EdgeStage<'a>>,
        /// Exact authorized custom domain, if specified.
        fqdn: Option<&'a str>,
        /// Subdomain coverage requires an eligible plan and matching certificate.
        wildcard: Option<bool>,
    },
    /// Choose a default destination for unmatched requests.
    Route(EdgeStage<'a>),
    /// Review link and certificate lifecycle independently.
    Tls {
        /// Reviewed forward link.
        next: Option<EdgeStage<'a>>,
        /// New certificate configuration, absent when updating only the link.
        certificate: Option<EdgeCertificate<'a>>,
    },
    /// Review any policy relaxation, including exclusions.
    Waf {
        /// Reviewed backend.
        backend: Option<ResourceId<'a>>,
        /// Exact mode, including any disabling or logging-only change.
        mode: Option<&'a str>,
        /// Sensitivity level.
        level: Option<u32>,
        /// Exact list, including explicit clearing.
        exclusions: Option<&'a [u32]>,
    },
}

/// One first-match routing rule. Empty filters explicitly match all traffic.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EdgeRule<'a> {
    /// Ordered method filters; empty matches all methods.
    pub methods: &'a [&'a str],
    /// Exact provider-side path regex. Never executed by the SDK.
    pub path: Option<&'a str>,
    /// Exact provider-side host regex. Never an outbound header.
    pub host: Option<&'a str>,
    /// Backend or WAF stage.
    pub next: EdgeStage<'a>,
}

/// Position of new route rules relative to the independently observed list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgePosition {
    /// Before this position.
    Before(u64),
    /// After this position.
    After(u64),
}

/// Single independently reviewed Edge operation. No automatic follow-on steps.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum EdgeChange<'a> {
    /// Create a pipeline with this name.
    CreatePipeline(&'a str),
    /// Edit this pipeline.
    UpdatePipeline(ResourceId<'a>),
    /// Remove this pipeline and its reviewed dependencies.
    DeletePipeline(ResourceId<'a>),
    /// Subscribe to this exact published plan.
    SelectPlan(&'a str),
    /// Unsubscribe this project after reviewing all affected pipelines.
    DeleteCurrentPlan,
    /// Create a stage under this pipeline.
    CreateStage(ResourceId<'a>, EdgeConfig<'a>),
    /// Update this stage after checking any live traffic and old certificates.
    UpdateStage(ResourceId<'a>, EdgeConfig<'a>),
    /// Explicit backend, pipeline and replacement origin, in that order.
    UpdateBackendIn(ResourceId<'a>, ResourceId<'a>, EdgeOrigin<'a>),
    /// Remove this detached stage. Check certificate and secret dependencies first.
    DeleteStage(EdgeStage<'a>),
    /// Attach the second ID as a DNS head of the first pipeline.
    AddHead(ResourceId<'a>, ResourceId<'a>),
    /// Detach the second ID from the first pipeline.
    RemoveHead(ResourceId<'a>, ResourceId<'a>),
    /// Replace the old DNS head with the new one on this pipeline.
    SwapHead(ResourceId<'a>, ResourceId<'a>, ResourceId<'a>),
    /// Insert new rules without replacing the existing list.
    AddRules(ResourceId<'a>, EdgePosition, &'a [EdgeRule<'a>]),
    /// Replace the complete rule list in this exact order.
    ReplaceRules(ResourceId<'a>, &'a [EdgeRule<'a>]),
    /// Clear all rules, leaving the stage's default route.
    ClearRules(ResourceId<'a>),
    /// Purge only these exact assets from the reviewed pipeline.
    PurgeAssets(ResourceId<'a>, &'a [&'a str]),
    /// Invalidate the entire reviewed pipeline cache.
    PurgeAll(ResourceId<'a>),
    /// Create an endpoint on this private network in this region.
    CreateEndpoint(ResourceId<'a>, Region),
    /// Delete this endpoint after verifying dependent pipelines.
    DeleteEndpoint(ResourceId<'a>),
    /// Replace the full list of endpoints on a pipeline.
    SetEndpoints(ResourceId<'a>, &'a [ResourceId<'a>]),
    /// Disconnect every endpoint from a pipeline.
    ClearEndpoints(ResourceId<'a>),
    /// Validate an authorized domain and CNAME target only.
    CheckDomain(&'a str, &'a str),
    /// Validate this authorized load balancer only.
    CheckBalancer(EdgeBalancer<'a>),
    /// Validate a protected inline PEM chain for this authorized domain.
    CheckInlinePem(&'a str),
    /// Validate the referenced secret in this region for this domain.
    CheckSecret(&'a str, ResourceId<'a>, Region),
}
