use super::*;
use crate::control::execute::{Approval as Charge, Decision, PlanError};
use crate::workflow::WorkflowError;
use apple_silicon::v1alpha1::api::GetRunner;

/// Additional effects to acknowledge for a specific Apple silicon operation.
/// These do not replace the ordinary execution permit or server-side IAM.
#[derive(Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum AppleEffect {
    /// Install a beta OS image.
    BetaImage,
    /// Allow kernel extensions on the installation.
    KernelExtensions,
    /// Enable Private Network support.
    EnableVpc,
    /// Disable Private Network support.
    DisableVpc,
    /// Schedule automatic removal as soon as the server becomes deletable.
    ScheduleDeletion,
    /// Cancel automatic removal, potentially continuing charges.
    CancelDeletion,
    /// Accept destruction of the entire disk and configuration during reinstall.
    Erase,
    /// Stop and restart this server.
    Reboot,
    /// Permanently release this server after all time constraints pass.
    Release,
    /// Change the runner set, including removal of omitted entries.
    ReplaceRunners,
    /// Allow a runner installation download on the server.
    DownloadRunner,
    /// Change server-local runner status or inspect server-local user settings.
    LocalConfiguration,
    /// Replace the complete network set and remove unlisted associations.
    ReplaceNetworks,
    /// Permit the service to choose the next available private address.
    AutomaticAddress,
}

/// Evidence for one exact Apple silicon operation. Default denies all changes.
///
/// Supply facts from trusted configuration and independent reads. Discard these
/// observations after dispatch, cancellation or any change to remote state.
/// Borrowed observations avoid copying provider credentials into the review.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct AppleReview<'a> {
    binding: Option<(&'static str, AccountScope<'a>, Zone)>,
    path: &'a [&'a str],
    effects: &'a [AppleEffect],
    pub(super) server: Option<&'a ControlResponse<GetServer>>,
    pub(super) runner: Option<&'a ControlResponse<GetRunner>>,
    pub(super) now: Option<Timestamp>,
    pub(super) offer: Option<&'a ControlResponse<GetServerType>>,
    pub(super) image: Option<&'a ControlResponse<GetOS>>,
    pub(super) lease: Option<AppleLease<'a>>,
    pub(super) names: &'a [&'a str],
    pub(super) destination: Option<(&'a str, &'a str)>,
    pub(super) runners: Option<&'a [&'a str]>,
    pub(super) networks: Option<&'a [&'a str]>,
    pub(super) addresses: &'a [(&'a str, &'a [&'a str])],
}

impl<'a> Intent<'a> {
    /// Replace prior product evidence with an independent Apple silicon review.
    pub const fn apple(mut self, review: &'a AppleReview<'a>) -> Self {
        self.approval = Approval::Apple(review);
        self
    }
}

impl<'a> AppleReview<'a> {
    /// Select the versioned operation, exact account, zone and ordered path
    /// arguments excluding the zone. Use an empty slice for a collection.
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

    /// Acknowledge only the effects of this operation.
    pub const fn effects(mut self, effects: &'a [AppleEffect]) -> Self {
        self.effects = effects;
        self
    }

    /// Bind an independent server observation, not an identifier from a body.
    pub const fn server(mut self, server: &'a ControlResponse<GetServer>) -> Self {
        self.server = Some(server);
        self
    }

    /// Confirm the current runner before replacement or deletion.
    pub const fn runner(mut self, runner: &'a ControlResponse<GetRunner>) -> Self {
        self.runner = Some(runner);
        self
    }

    /// UTC time independently observed for release eligibility.
    pub const fn observed_at(mut self, now: Timestamp) -> Self {
        self.now = Some(now);
        self
    }

    /// Select the reviewed offer for reinstall or release. A paid order or
    /// change instead takes its offer from the bound lease.
    pub const fn offer(mut self, offer: &'a ControlResponse<GetServerType>) -> Self {
        self.offer = Some(offer);
        self
    }

    /// Confirm an explicit OS. Omission selects only the reviewed offer default.
    pub const fn image(mut self, image: &'a ControlResponse<GetOS>) -> Self {
        self.image = Some(image);
        self
    }

    /// Bind the independently priced term, machine count and public bandwidth.
    pub const fn lease(mut self, lease: AppleLease<'a>) -> Self {
        self.lease = Some(lease);
        self
    }

    /// Exact reviewed names in request order for an individual or atomic order.
    pub const fn names(mut self, names: &'a [&'a str]) -> Self {
        self.names = names;
        self
    }

    /// Confirm the exact approved provider and HTTPS destination for runner data.
    /// No runner token is stored in this decision.
    pub const fn runner_destination(mut self, provider: &'a str, url: &'a str) -> Self {
        self.destination = Some((provider, url));
        self
    }

    /// Confirm the exact runner configuration IDs to apply or report.
    pub const fn runners(mut self, ids: &'a [&'a str]) -> Self {
        self.runners = Some(ids);
        self
    }

    /// Supply the complete current set of attached Private Network IDs.
    /// An empty slice means confirmed empty, not unknown.
    pub const fn networks(mut self, ids: &'a [&'a str]) -> Self {
        self.networks = Some(ids);
        self
    }

    /// Confirm each network and its intended IPAM assignments. An empty
    /// address list also needs the automatic-address acknowledgement.
    pub const fn addresses(mut self, expected: &'a [(&'a str, &'a [&'a str])]) -> Self {
        self.addresses = expected;
        self
    }

    pub(super) fn require(&self, effect: AppleEffect) -> Result<()> {
        self.effects
            .contains(&effect)
            .then_some(())
            .ok_or(ContractError::Intent)
    }
}

pub(super) fn checked<'a>(
    s: Subject<'_>,
    spec: &Spec,
    intent: Intent<'a>,
) -> Result<&'a AppleReview<'a>> {
    let Approval::Apple(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if review.binding != Some((spec.key, s.account(), zone(s)?)) {
        return Err(ContractError::Intent);
    }
    let mut supplied = review.path.iter().copied();
    for token in spec.template.split('/') {
        if let Some(field) = token.strip_prefix('{').and_then(|v| v.strip_suffix('}'))
            && field != "zone"
            && Some(text(s, field)?) != supplied.next()
        {
            return Err(ContractError::Intent);
        }
    }
    if supplied.next().is_some() {
        return Err(ContractError::Intent);
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    Ok(review)
}

impl Subject<'_> {
    /// A price for a different order must not satisfy this order's permit.
    pub(in crate::control::api) fn check_apple_cost(
        self,
        spec: &Spec,
        decision: &Decision<'_>,
    ) -> core::result::Result<(), PlanError> {
        if spec.owner != 41
            || !matches!(
                spec.risk,
                Risk::BillableMutation | Risk::BillableDestructive
            )
        {
            return Ok(());
        }
        let wrong = PlanError::Workflow(WorkflowError::WrongApproval);
        let (Approval::Apple(review), Decision::Confirm { approval, .. }) =
            (self.intent.approval, decision)
        else {
            return Err(wrong);
        };
        let Some(lease) = review.lease else {
            return Err(wrong);
        };
        match approval {
            Charge::BillableMutation(cost) | Charge::BillableDestructive(cost)
                if *cost == lease.cost() =>
            {
                Ok(())
            }
            _ => Err(wrong),
        }
    }
}
