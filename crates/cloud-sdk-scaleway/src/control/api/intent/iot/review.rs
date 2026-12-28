//! Independent, operation-specific approvals for IoT Hub v1.
//!
//! The review itself is not a permit. Verify account ownership, current
//! limits, destination trust and cost separately before authorizing a call.
//! Treat all names, topic filters, resource IDs and observations as sensitive.

use super::*;

/// A credential decision is separate from changing resources or accepting
/// a protected response. Never put passwords or private keys in the review.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Credentials {
    /// No new credential, export credential or trust operation.
    #[default]
    None,
    /// Capture a newly provisioned device's one-time key.
    IssueDevice,
    /// Revoke the old device credential and collect its replacement.
    RotateDevice,
    /// Install a verified device certificate, bypassing normal hub CA checks.
    PinDevice,
    /// Inspect an existing device certificate, never its private key.
    InspectDevice,
    /// Verify and rotate the hub CA, including the signed ownership challenge.
    ReplaceAuthority,
    /// Inspect the hub CA without installing it.
    InspectAuthority,
    /// Collect a new device-unaware network's one-time publishing secret.
    IssueNetwork,
    /// Inspect the full destination, including potentially protected fields.
    InspectRoute,
    /// Supply or replace a dedicated database credential.
    DatabasePassword,
    /// Replace the reviewed set of outbound headers including any credentials.
    RestHeaders,
}

/// One reviewed window. The remote service chooses sample granularity.
#[derive(Clone, Copy)]
pub struct Window {
    /// Explicit start, equal to the request's start_date.
    pub start: Timestamp,
    /// Upper bound at review time, including any tolerated clock skew.
    pub through: Timestamp,
    /// Maximum total samples, across all series.
    pub samples: usize,
}

/// Desired effective hub settings, including any unchanged values.
#[derive(Clone, Copy)]
pub struct HubSettings<'a> {
    /// Exact reviewed name; it can participate in message filters.
    pub name: &'a str,
    /// Reviewed plan and associated price.
    pub plan: &'a str,
    /// Disable event publication.
    pub disable_events: bool,
    /// Literal event prefix, normally `$SCW/events`.
    pub prefix: &'a str,
    /// Admit new identities based on the custom CA and certificate names.
    pub provision: bool,
}

/// Exact list of reviewed MQTT topic filters. Rejecting a list permits
/// everything else; an empty reject list therefore grants full access.
#[derive(Clone, Copy)]
pub enum Filters<'a> {
    /// Allow only listed topics.
    Accept(&'a [&'a str]),
    /// Allow all except listed topics, including future topics.
    Reject(&'a [&'a str]),
}

/// Effective connection and message permissions, not just the changed flags.
#[derive(Clone, Copy)]
pub struct DevicePolicy<'a> {
    /// Permit plaintext and server-only TLS, exposing device-ID authentication.
    pub allow_insecure: bool,
    /// Permit sharing one identity across physical devices.
    pub multiple: bool,
    /// Approved publication scope.
    pub publish: Filters<'a>,
    /// Approved subscription scope.
    pub subscribe: Filters<'a>,
    /// Permit reviewed beta templates including name-dependent permissions.
    pub templates: bool,
}

/// Network scope. Network publication bypasses device-level filters.
#[derive(Clone, Copy)]
pub enum Prefix<'a> {
    /// Nonempty fixed prefix.
    Limited(&'a str),
    /// Approve publication throughout the hub's topic space.
    EntireHub,
}

/// A named, complete export destination; never used as an SDK HTTP origin.
#[derive(Clone, Copy)]
pub enum Export<'a> {
    /// Object storage receives the message payload. Per-topic mode overwrites.
    Bucket {
        /// Approved bucket region.
        region: Region,
        /// Independently checked bucket.
        bucket: BucketName<'a>,
        /// Approved key prefix, empty only for whole-bucket access.
        prefix: &'a str,
        /// Approve overwriting one object per topic rather than one per message.
        overwrite: bool,
    },
    /// A separately administered SQL destination.
    Database {
        /// Lowercase postgresql or mysql.
        engine: &'a str,
        /// Approved server name or public IPv4 address.
        host: &'a str,
        /// Approved port.
        port: u16,
        /// Target database.
        database: &'a str,
        /// Dedicated restricted user.
        user: &'a str,
        /// Exact statement reviewed by the database owner.
        query: &'a str,
    },
    /// One external HTTPS integration. Verify final resolution and redirect
    /// handling separately; strings alone cannot establish destination trust.
    Rest {
        /// Explicit verb, including any destructive effects.
        verb: &'a str,
        /// Complete HTTPS URI, without inline credentials.
        uri: &'a str,
        /// Exact header names, without the values.
        headers: &'a [&'a str],
    },
}

/// Complete reviewed export policy after a create or update.
#[derive(Clone, Copy)]
pub struct RoutePlan<'a> {
    /// Route label.
    pub name: &'a str,
    /// Exact MQTT filter for the export.
    pub topic: &'a str,
    /// Acknowledge exporting a range of topics including future messages.
    pub wildcards: bool,
    /// Effective destination.
    pub export: Export<'a>,
}

/// Independent billing review for a device move. The control ledger
/// classifies the operation as destructive even when a transfer incurs fees.
#[derive(Clone, Copy)]
pub enum MoveCost<'a> {
    /// The reviewed price schedule explicitly confirms no additional fees.
    NoAdditionalCharge,
    /// Positive quoted amount within an independently approved ceiling.
    Quoted(&'a crate::control::execute::PlanCost),
}

/// One operation's intended effect. Reusing the same variant on another
/// operation still requires a new operation-bound review.
#[derive(Clone, Copy, Default)]
pub enum Action<'a> {
    /// Project-filtered ListHubs.
    #[default]
    Hubs,
    /// GetHub, GetHubCA or list a single hub's devices, networks or routes.
    InspectHub,
    /// Create a hub with explicit settings.
    CreateHub(&'a HubSettings<'a>),
    /// Change settings only from a checked, stable hub.
    ChangeHub {
        /// Checked hub.
        before: &'a View<'a, m::Hub>,
        /// Approved result.
        settings: &'a HubSettings<'a>,
    },
    /// Enable or disable this hub after checking traffic and fees.
    PowerHub(&'a View<'a, m::Hub>),
    /// Remove this hub and individually review dependent destruction.
    DestroyHub {
        /// Checked hub.
        before: &'a View<'a, m::Hub>,
        /// Explicit force deletion of all devices, not implied by hub removal.
        devices: bool,
    },
    /// Replace the hub's CA after verifying the challenge signature and CN.
    InstallAuthority {
        /// Checked hub, including provisioning policy.
        before: &'a View<'a, m::Hub>,
        /// Exact approved public PEM.
        ca: &'a str,
        /// Verified challenge certificate with hub ID as its common name.
        challenge: &'a str,
    },
    /// Query hub metrics without a device selector.
    HubMetrics(Window),
    /// Get a device or its public certificate in the reviewed hub.
    InspectDevice(ResourceId<'a>),
    /// Read bounded device metrics.
    DeviceMetrics(ResourceId<'a>, Window),
    /// Register a named device and its complete permission policy.
    CreateDevice {
        /// Ready target hub.
        hub: &'a View<'a, m::Hub>,
        /// Approved name, possibly exposed in events and templates.
        name: &'a str,
        /// Approved effective policy.
        policy: &'a DevicePolicy<'a>,
    },
    /// Change permissions, edit metadata or move between hubs.
    ChangeDevice {
        /// Current device in the original reviewed hub.
        before: &'a View<'a, m::Device>,
        /// Approved effective policy.
        policy: &'a DevicePolicy<'a>,
        /// Separate cost and destination approval for a move. The target
        /// must be ready and in the same project and region.
        move_to: Option<(&'a View<'a, m::Hub>, MoveCost<'a>)>,
    },
    /// Re-enable exactly these existing permissions.
    Activate(&'a View<'a, m::Device>, &'a DevicePolicy<'a>),
    /// Disable without granting removal or credential rotation.
    Deactivate(&'a View<'a, m::Device>),
    /// Permanently remove a verified device.
    DestroyDevice(&'a View<'a, m::Device>),
    /// Renew the managed keypair.
    RenewDevice(&'a View<'a, m::Device>),
    /// Install this verified custom public certificate.
    PinDevice(&'a View<'a, m::Device>, &'a str),
    /// GetNetwork for this identifier.
    InspectNetwork(ResourceId<'a>),
    /// Bridge external publications into this hub without per-device checks.
    Bridge {
        /// Approved network label.
        name: &'a str,
        /// rest or sigfox.
        kind: &'a str,
        /// Publication scope.
        prefix: Prefix<'a>,
        /// Number of existing networks from a fresh inventory.
        existing: u32,
    },
    /// Revoke this integration and account for clients holding its secret.
    DestroyNetwork(&'a View<'a, m::Network>),
    /// Read full route configuration, not just summary metadata.
    InspectRoute(ResourceId<'a>),
    /// Export messages to a specified destination; includes the existing count.
    CreateRoute(&'a RoutePlan<'a>, u32),
    /// Compare a fresh GetRoute result to a full approved post-change plan.
    ChangeRoute(&'a View<'a, m::Route>, &'a RoutePlan<'a>),
    /// Remove a route after checking dependent consumers.
    DestroyRoute(&'a View<'a, m::Route>),
    /// List this twin's sensitive document names.
    ListDocuments(ResourceName<'a>),
    /// Get exactly this document.
    ReadDocument(ResourceName<'a>, ResourceName<'a>),
    /// PUT without a version can **overwrite** a concurrently created document.
    UnconditionalPut(ResourceName<'a>, ResourceName<'a>),
    /// PUT replacement or recursive PATCH bound to a specific version.
    WriteDocument(ResourceName<'a>, ResourceName<'a>, u32),
    /// Delete one checked document after independent confirmation of freshness.
    DestroyDocument(&'a View<'a, m::TwinDocument>),
    /// Delete all documents, not just a page or a name prefix.
    DestroyAll(ResourceName<'a>),
}

/// Operation-, account-, locality- and hub-bound evidence. The empty
/// review authorizes nothing. Does not prove IAM permission or freshness.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct Review<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) region: Option<Region>,
    pub(super) hub: Option<ResourceId<'a>>,
    pub(super) action: Action<'a>,
    pub(super) credentials: Credentials,
}

impl<'a> Review<'a> {
    /// Bind one decision. `hub` is absent for hub listing and creation only.
    /// For twins independently confirm the relationship to the expected hub:
    /// the provider sends no separate hub ID on these paths.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        hub: Option<ResourceId<'a>>,
        action: Action<'a>,
        credentials: Credentials,
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            region: Some(region),
            hub,
            action,
            credentials,
        }
    }

    pub(super) fn parent(self) -> Result<&'a str> {
        self.hub.map(ResourceId::as_str).ok_or(ContractError::Scope)
    }
}

impl<'a> Intent<'a> {
    /// Select only this IoT review, replacing any product approval.
    pub const fn iot(mut self, review: &'a Review<'a>) -> Self {
        self.approval = Approval::Iot(review);
        self
    }
}
