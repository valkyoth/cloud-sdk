use super::*;
use crate::identity::{BucketName, Region, Zone};
use autoscaling::v1alpha2::api::GetGroup;
use cloud_sdk::operation::{CurrencyCode, PlanCost};
use instance::v1::api::PlanBlockMigration;

/// Side effects that need a separate explicit decision, in addition to C13.
/// Approve only the effects of the one operation under review.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComputeEffect {
    /// Public image or snapshot visibility.
    Publish,
    /// Broadening a rule, changing group defaults, or removing existing protection.
    NetworkPolicy,
    /// Replacement or clearing of an entire association, property or rule set.
    Replace,
    /// Removal of deletion protection or reset of an administrator key.
    RemoveProtection,
    /// Irreversible transition to routed IPs.
    RoutedIp,
    /// Termination including loss of local disks, or cascading deletion of children.
    Cascade,
    /// Move an existing attachment between servers.
    Move,
    /// Caller verified compatibility, quotas, storage limits and capacity costs.
    Resize,
    /// Legacy block migration eligibility and a complete review of all affected resources.
    LegacyMigration,
    /// Delegate Instance management, including the managed IAM application and
    /// Cockpit metrics token used by Autoscaling.
    ManagedScaling,
}

/// Independent, current power observation. Unknown and transitional states are
/// intentionally not convertible to one of these preconditions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServerPower {
    /// Fully stopped.
    Stopped,
    /// Stopped without releasing the hypervisor slot.
    StoppedInPlace,
    /// Running.
    Running,
    /// Paused on a supporting API version.
    Paused,
}

/// Extra evidence for one compute mutation. Default grants nothing.
///
/// Obtain identifiers and observations independently of the untrusted input.
/// These local facts are not server-side compare-and-swap or proof of IAM.
/// Discard the review after dispatch, cancellation or any change to remote state.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct ComputeIntent<'a> {
    pub(super) binding: Option<(&'static str, AccountScope<'a>, Zone)>,
    pub(super) path: &'a [&'a str],
    effects: &'a [ComputeEffect],
    pub(super) server: Option<(ServerPower, bool, bool)>,
    pub(super) action: Option<&'a str>,
    pub(super) attached: Option<(&'a str, Option<&'a str>)>,
    pub(super) disk_size: Option<u64>,
    pub(super) smtp: Option<bool>,
    pub(super) object: Option<(BucketName<'a>, Region, &'a str)>,
    pub(super) migration: Option<&'a ControlResponse<PlanBlockMigration>>,
    pub(super) group: Option<&'a ControlResponse<GetGroup>>,
    pub(super) capacity: Option<(&'a str, u32)>,
}

impl<'a> Intent<'a> {
    /// Bind independent compute evidence. Does not grant cost or transport authority.
    pub const fn compute(mut self, review: &'a ComputeIntent<'a>) -> Self {
        self.approval = Approval::Compute(review);
        self
    }
}

impl<'a> ComputeIntent<'a> {
    /// Select the reviewed versioned operation, account, zone and all remaining
    /// path arguments in template order. Use an empty slice for a collection.
    pub fn for_operation<O: Operation>(
        account: AccountScope<'a>,
        zone: Zone,
        path: &'a [&'a str],
    ) -> Self {
        Self {
            binding: Some((O::ID, account, zone)),
            path,
            ..Self::default()
        }
    }

    /// Explicitly acknowledge the reviewed side effects.
    pub const fn effects(mut self, effects: &'a [ComputeEffect]) -> Self {
        self.effects = effects;
        self
    }

    /// Supply the server's observed power, deletion protection and placement membership.
    pub const fn server(
        mut self,
        power: ServerPower,
        protected: bool,
        in_placement_group: bool,
    ) -> Self {
        self.server = Some((power, protected, in_placement_group));
        self
    }

    /// Independently authorize an exact Instance v1 action, e.g. `"poweron"`.
    pub const fn action(mut self, action: &'a str) -> Self {
        self.action = Some(action);
        self
    }

    /// Identify the reviewed resource and its current server. `None` means
    /// confirmed unattached, not "unknown".
    pub const fn attachment(mut self, resource: &'a str, server: Option<&'a str>) -> Self {
        self.attached = Some((resource, server));
        self
    }

    /// Supply the previous size in bytes; volume shrink is never implicit.
    pub const fn disk_size(mut self, bytes: u64) -> Self {
        self.disk_size = Some(bytes);
        self
    }

    /// Preserve the observed read-only SMTP setting on a full security group PUT.
    pub const fn default_security(mut self, enabled: bool) -> Self {
        self.smtp = Some(enabled);
        self
    }

    /// Confirm the exact separately authorized Object Storage source or destination.
    pub const fn object(mut self, bucket: BucketName<'a>, region: Region, key: &'a str) -> Self {
        self.object = Some((bucket, region, key));
        self
    }

    /// Bind a checked experimental plan before applying its validation key.
    pub const fn migration(mut self, plan: &'a ControlResponse<PlanBlockMigration>) -> Self {
        self.migration = Some(plan);
        self
    }

    /// Supply the last checked group observation for an update, refresh or delete.
    pub const fn group(mut self, current: &'a ControlResponse<GetGroup>) -> Self {
        self.group = Some(current);
        self
    }

    /// Confirm the template and upper bound on group size, not a price quote.
    pub const fn capacity(mut self, template: &'a str, maximum: u32) -> Self {
        self.capacity = Some((template, maximum));
        self
    }

    /// Compute the cost of the reviewed maximum plus ancillary charges.
    /// Supply independent integer prices in the same currency, scale and
    /// billing interval. Submit the result separately in the C13 decision.
    pub fn capacity_cost(
        &self,
        currency: CurrencyCode,
        scale: u8,
        per_instance: u128,
        ancillary: u128,
        ceiling: u128,
    ) -> Result<PlanCost> {
        let (_, maximum) = self.capacity.ok_or(ContractError::Intent)?;
        if maximum == 0 || per_instance == 0 {
            return Err(ContractError::Value);
        }
        let observed = per_instance
            .checked_mul(u128::from(maximum))
            .and_then(|v| v.checked_add(ancillary))
            .ok_or(ContractError::Limit)?;
        PlanCost::new(currency, scale, observed, ceiling).map_err(|_| ContractError::Limit)
    }

    pub(super) fn require(&self, effect: ComputeEffect) -> Result<()> {
        self.effects
            .contains(&effect)
            .then_some(())
            .ok_or(ContractError::Intent)
    }

    pub(super) fn power(&self) -> Result<ServerPower> {
        self.server.map(|v| v.0).ok_or(ContractError::Intent)
    }

    pub(super) fn can_remove(&self) -> Result<ServerPower> {
        match self.server {
            Some((state, false, _)) => Ok(state),
            _ => Err(ContractError::Intent),
        }
    }

    pub(super) fn relationship(&self, resource: &str, server: Option<&str>) -> Result<()> {
        if self.attached != Some((resource, server)) {
            return Err(ContractError::Intent);
        }
        Ok(())
    }
}

pub(super) fn review<'a>(
    s: Subject<'_>,
    spec: &Spec,
    intent: Intent<'a>,
) -> Result<&'a ComputeIntent<'a>> {
    let Approval::Compute(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    if review.binding != Some((spec.key, s.account(), zone)) {
        return Err(ContractError::Intent);
    }
    let mut supplied = review.path.iter();
    for token in spec.template.split('/') {
        if let Some(field) = token.strip_prefix('{').and_then(|v| v.strip_suffix('}'))
            && field != "zone"
            && s.path(field).map(Part::text).transpose()? != supplied.next().copied()
        {
            return Err(ContractError::Intent);
        }
    }
    if supplied.next().is_some() {
        return Err(ContractError::Intent);
    }
    if spec.method == Method::Patch
        && s.fields
            .iter()
            .all(|pair| !matches!(pair.field.location, Location::Body | Location::Raw))
    {
        return Err(ContractError::Missing);
    }
    if spec.method == Method::Put {
        review.require(ComputeEffect::Replace)?;
    }
    Ok(review)
}
