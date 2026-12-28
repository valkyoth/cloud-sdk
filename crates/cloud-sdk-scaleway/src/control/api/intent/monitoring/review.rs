use super::*;

/// Independent tenant and effect evidence. The default admits nothing.
/// Never log the evidence: it may identify users or export destinations.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct Review<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) locality: Option<Locality>,
    pub(super) action: Option<Action<'a>>,
    pub(super) legacy: bool,
}

impl<'a> Review<'a> {
    /// Bind one decision to an operation, project and exact control locality.
    pub const fn new<O: Operation>(
        account: AccountScope<'a>,
        locality: Locality,
        action: Action<'a>,
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            locality: Some(locality),
            action: Some(action),
            legacy: false,
        }
    }
    /// Required only for the nine deprecated rows. Does not enable legacy login.
    pub const fn legacy(mut self) -> Self {
        self.legacy = true;
        self
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval. Also set sensitive handling and,
    /// for DataViz, experimental use.
    pub const fn monitoring(mut self, review: &'a Review<'a>) -> Self {
        self.approval = Approval::Monitoring(review);
        self
    }
}

/// One operation-specific decision. Views must come from fresh checked reads.
#[derive(Clone, Copy)]
pub enum Action<'a> {
    /// Project-filtered inventory, catalog or settings read.
    Inspect,
    /// GetDataSource or GetDeployment by independently observed UUID.
    Get(ResourceId<'a>),
    /// Get one dashboard by name.
    Dashboard(&'a str),
    /// Sync all regional sources and enabled alert managers into Grafana.
    SyncAll,
    /// Apply a reviewed legacy plan, including all pricing and retention fields.
    Plan(&'a View<'a, g::Plan>),
    /// Create a legacy viewer or editor and protect the one-time password.
    GrafanaUser(&'a str, Role),
    /// Reset or remove a legacy user. Supply the original inventory request's
    /// project alongside the row; GrafanaUser does not echo it.
    ExistingUser(ProjectId<'a>, &'a View<'a, g::GrafanaUser>),
    /// Inspect a single token (not a secret retrieval).
    GetToken(ResourceName<'a>),
    /// Issue exactly these independent regional grants.
    IssueToken(&'a str, &'a [Grant]),
    /// Permanently revoke a reviewed token and all its grants.
    RevokeToken(&'a View<'a, r::Token>),
    /// Create or update one source. A reduction can permanently lose data.
    Source(&'a SourcePlan<'a>),
    /// Destroy a custom source and all associated data.
    EraseSource(&'a View<'a, r::DataSource>),
    /// Allowed Scaleway sources for an optionally filtered project inventory.
    Exports(&'a [&'a View<'a, r::DataSource>]),
    /// Get one exporter linked to this Scaleway source.
    GetExport(&'a View<'a, r::DataSource>, ResourceId<'a>),
    /// Disclose telemetry to exactly one external system.
    Export(&'a ExportPlan<'a>),
    /// Stop and remove this export from this source.
    RemoveExport(&'a View<'a, r::DataSource>, &'a View<'a, r::Exporter>),
    /// Enable one disabled regional manager.
    EnableManager(&'a View<'a, r::AlertManager>),
    /// Delete all contact points and disable managed alerts with this manager.
    DisableAndClear(&'a View<'a, r::AlertManager>),
    /// Change delivery of managed alerts on an enabled manager.
    Managed(&'a View<'a, r::AlertManager>, bool),
    /// Send a real test notification to all configured receivers.
    NotifyAll(&'a View<'a, r::AlertManager>),
    /// Add or update one recipient and its resolved-notification setting.
    Contact(&'a View<'a, r::AlertManager>, &'a str, bool),
    /// Remove one recipient from the default receiver.
    RemoveContact(&'a View<'a, r::AlertManager>, &'a str),
    /// Change only this selection of preconfigured rules.
    Rules(Rules<'a>),
    /// Read alerts for one checked source, including the default metrics source.
    Alerts(&'a View<'a, r::DataSource>),
    /// Provision a distinct DataViz deployment.
    Deploy(&'a DeploymentPlan<'a>),
    /// Act on the verified deployment or its children.
    Deployment(&'a View<'a, d::Deployment>, Change<'a>),
}

/// No administrator role is available through legacy Cockpit users.
#[derive(Clone, Copy)]
pub enum Role {
    /// Dashboard read access.
    Viewer,
    /// Create and edit dashboards.
    Editor,
}

/// Explicit empty-list semantics for regional rule changes.
#[derive(Clone, Copy)]
pub enum Rules<'a> {
    /// A nonempty set of preconfigured rule IDs.
    Selected(&'a [ResourceId<'a>]),
    /// Empty wire array changes every preconfigured rule.
    All,
}

/// Reviewed *effective* limits. Include retained and defaulted values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Limits {
    /// Samples per second and active series.
    Metrics(u64, u32),
    /// Bytes per second.
    Logs(u64),
    /// Bytes per second.
    Traces(u64),
    /// Product source without configurable ingestion limits.
    Product(CockpitKind),
}

/// A change to data retention or ingestion capacity. Verify the region of
/// GetConfig separately: the provider does not echo it in the response.
pub struct SourcePlan<'a> {
    /// Independently retained region of the GetConfig request.
    pub config_region: Region,
    /// GetConfig read in the reviewed region.
    pub config: &'a View<'a, r::GetConfigResponse>,
    /// Current source on PATCH; absent on creation.
    pub previous: Option<&'a View<'a, r::DataSource>>,
    /// Final data source name.
    pub name: &'a str,
    /// Effective retention in days.
    pub days: u32,
    /// Final ingestion ceilings, including defaults and retained limits.
    pub limits: Limits,
    /// True exactly when the retention period shrinks.
    pub discard_history: bool,
}

/// Exact grant to forward Scaleway telemetry, never token material.
pub struct ExportPlan<'a> {
    /// Scaleway logs or metrics in this project and region.
    pub source: &'a View<'a, r::DataSource>,
    /// Previously observed exporter on PATCH; absent on creation.
    pub previous: Option<&'a View<'a, r::Exporter>>,
    /// Final export name.
    pub name: &'a str,
    /// Final destination and credential change.
    pub target: ExportTarget<'a>,
    /// Exact permitted product selection.
    pub products: Products<'a>,
}

/// Review endpoint ownership, TLS, redirects and secret recipients independently.
#[derive(Clone, Copy)]
pub enum ExportTarget<'a> {
    /// Datadog website URL, and whether a fresh key is being supplied.
    Datadog(&'a str, bool),
    /// Secure OTLP URL, exact final header names and explicit header replacement.
    Otlp(&'a str, &'a [&'a str], bool),
}

/// Future product inclusion is an independent disclosure decision.
#[derive(Clone, Copy)]
pub enum Products<'a> {
    /// Nonempty names checked against the eligible product catalog by the caller.
    Only(&'a [&'a str]),
    /// All current and future integrated products.
    CurrentAndFuture,
}

/// DataViz create-time constraints. Check published capacity and cost independently.
pub struct DeploymentPlan<'a> {
    /// Exact deployment name.
    pub name: &'a str,
    /// Full tag set.
    pub tags: &'a [&'a str],
    /// Number of nodes to purchase.
    pub count: u32,
    /// Observed offer in this region.
    pub node: &'a View<'a, d::NodeType>,
    /// Observed version in this region.
    pub version: &'a View<'a, d::Version>,
    /// Trusted comparison time for version retirement.
    pub now: Timestamp,
    /// Explicit beta consent for a beta offer or version.
    pub beta: bool,
    /// Volume class and exact bytes, or no explicit volume.
    pub volume: Option<(&'a str, u64)>,
    /// Approved public or network endpoints.
    pub endpoints: &'a [Exposure<'a>],
    /// Optional initial account; a password is required with it.
    pub user: Option<&'a str>,
}

/// No implicit switch from a private network to public access.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Exposure<'a> {
    /// Internet exposure explicitly approved.
    Public,
    /// Independently checked private network in the selected region.
    Private(ResourceId<'a>),
}

/// Child and lifecycle decisions bound to an existing DataViz deployment.
#[derive(Clone, Copy)]
pub enum Change<'a> {
    /// List users or certificates.
    Inventory,
    /// Apply only the reviewed metadata changes.
    Metadata(Option<&'a str>, Option<&'a [&'a str]>),
    /// Scale to this node count; a reduction is destructive.
    Nodes(u32),
    /// Grow the current volume, checked against the selected node type.
    Grow(u64, &'a View<'a, d::NodeType>),
    /// Remove deployment and data, after independent dependency review.
    Destroy,
    /// Add a previously absent endpoint.
    AddEndpoint(Exposure<'a>),
    /// Remove one exact endpoint. Confirm loss of last access separately.
    RemoveEndpoint(ResourceId<'a>, bool),
    /// Create, rotate or delete the named account as chosen by the operation.
    User(&'a str),
    /// Inspect or remove the identified certificate.
    Certificate(ResourceId<'a>),
    /// Install a separately verified public certificate (name and PEM).
    Trust(&'a str, &'a str),
    /// Read the deployment authority for independent trust verification.
    Authority,
}
