use super::*;

/// Explicit renewal or cancellation. No implicit term or provider default.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum MailboxTerm {
    /// Renew monthly.
    Monthly,
    /// Renew yearly.
    Yearly,
    /// Stop renewal, including the eventual loss of the mailbox.
    Canceled,
}

impl MailboxTerm {
    pub(super) const fn wire(self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
            Self::Canceled => "canceled",
        }
    }
}

/// Fresh routing inventory for one mailbox. Supply complete, unfiltered
/// (other than scope and mailbox) pages, not just enabled or ready rules.
/// Verify pending changes, access, downstream loops and recipients out of band.
#[derive(Clone, Copy)]
pub struct MailboxRouting<'a> {
    /// Exact parent with current status and address.
    pub mailbox: &'a ControlResponse<GetMailbox>,
    /// All current aliases, including any being deleted.
    pub aliases: &'a ControlResponse<ListAliases>,
    /// All destinations for this parent.
    pub forwardings: &'a ControlResponse<ListForwardings>,
    /// Exact current enabled and local copy settings.
    pub settings: &'a ControlResponse<GetMailboxForwarding>,
}

/// Independent C63 evidence. These choices do not replace IAM, sensitive
/// handling, cost consent, or C13's fresh precondition and delivery decision.
/// Never use stale inventories or observations from another account.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum MailboxChange<'a> {
    /// Register this exact domain, having independently verified ownership.
    RegisterDomain(&'a str),
    /// Inspect the ownership token and other DNS records of the checked domain.
    DomainRecords(&'a ControlResponse<GetDomain>),
    /// Confirm control of the zone and placement of the checked ownership record.
    ValidateDomain {
        /// Domain awaiting validation or a retry after validation failure.
        domain: &'a ControlResponse<GetDomain>,
        /// The fresh record set used for this review.
        records: &'a ControlResponse<GetDomainRecords>,
    },
    /// Remove an independently checked empty domain after DNS and access review.
    DeleteDomain(&'a ControlResponse<GetDomain>),
    /// Provision exactly the submitted accounts, passwords and subscription.
    Provision {
        /// Verified, ready domain.
        domain: &'a ControlResponse<GetDomain>,
        /// Complete unfiltered project inventory, including scheduled deletions.
        inventory: &'a ControlResponse<ListMailboxes>,
        /// All other occupied local parts in this domain (aliases, reservations).
        reserved: &'a [&'a str],
        /// Approved billing term for every account in the batch.
        term: MailboxTerm,
    },
    /// Change precisely the selected account's credential and/or commitment.
    UpdateMailbox {
        /// Current active account.
        mailbox: &'a ControlResponse<GetMailbox>,
        /// Explicit new commitment or cancellation; None leaves it unchanged.
        renewal: Option<MailboxTerm>,
        /// Independent confirmation of a password replacement.
        replace_password: bool,
    },
    /// Approve loss of access, contents, aliases and destinations after
    /// checking retention, backups, continuity and independent recovery.
    DeleteMailbox(MailboxRouting<'a>),
    /// Recover the scheduled-for-deletion account before its reported cutoff.
    RestoreMailbox {
        /// Fresh observation including the deletion timestamp.
        mailbox: &'a ControlResponse<GetMailbox>,
        /// Trusted current UTC time at review.
        now: Timestamp,
    },
    /// Get one alias, forwarding rule or forwarding configuration for this parent.
    Inspect(&'a ControlResponse<GetMailbox>),
    /// List aliases or forwarding rules. Every possible parent in the
    /// requested scope must be covered, including on subsequent pages.
    Inventory(&'a [&'a ControlResponse<GetMailbox>]),
    /// Add this exact alternate delivery address to the reviewed account.
    CreateAlias {
        /// Verified parent and all existing routes.
        routing: MailboxRouting<'a>,
        /// Independently reviewed full alias address, not just the local part.
        address: &'a str,
    },
    /// Change only the selected alias's description.
    UpdateAlias(MailboxRouting<'a>),
    /// Confirm removal of exactly this alias, including the loss of delivery.
    DeleteAlias(MailboxRouting<'a>),
    /// Authorize disclosure to an independently verified destination.
    CreateForwarding {
        /// Reviewed recipients and copy policy.
        routing: MailboxRouting<'a>,
        /// Exact approved destination.
        destination: &'a str,
    },
    /// Replace the selected destination after reviewing both recipients.
    UpdateForwarding {
        /// Reviewed recipients and copy policy.
        routing: MailboxRouting<'a>,
        /// Exact replacement address.
        destination: &'a str,
    },
    /// Remove the selected forwarding destination.
    DeleteForwarding(MailboxRouting<'a>),
    /// Approve the complete resulting policy, including all destinations.
    ForwardingPolicy {
        /// Current policy, parent and all reviewed recipients.
        routing: MailboxRouting<'a>,
        /// Resulting forwarding state, even for a partial update.
        enabled: bool,
        /// Explicitly false to approve no local copy.
        keep_copy: bool,
    },
}

/// A borrowed, action-specific review. Default grants no authority.
///
/// Bind exactly the record to be prepared; this does not dispatch anything
/// or replace the separate billable approval.
///
/// ```
/// use cloud_sdk_scaleway::{
///     control::{Intent, MailboxChange, MailboxReview, mailbox::v1alpha1::api::CreateDomain},
///     identity::{AccountScope, ProjectId},
/// };
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
/// let request = CreateDomain::request(project.as_str(), "example.test")?;
/// let evidence = MailboxReview::new(
///     AccountScope::Project(project),
///     &request,
///     MailboxChange::RegisterDomain("example.test"),
/// );
/// let intent = Intent::default().mailbox(&evidence);
/// # let _ = intent;
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Default)]
pub struct MailboxReview<'a> {
    binding: Option<(&'static str, AccountScope<'a>, MailboxChange<'a>)>,
    fields: &'a [Assigned<'a>],
}

impl<'a> MailboxReview<'a> {
    /// Bind the independently reviewed labels, identities, fields and
    /// account. Passwords must remain in the exact reviewed storage.
    #[must_use]
    pub const fn new<O: Operation>(
        account: AccountScope<'a>,
        request: &'a Record<'a, O>,
        change: MailboxChange<'a>,
    ) -> Self {
        Self {
            binding: Some((O::ID, account, change)),
            fields: request.values.as_slice(),
        }
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product decision. Sensitive handling remains
    /// a separate opt-in for private reads, credentials and routing.
    pub const fn mailbox(mut self, review: &'a MailboxReview<'a>) -> Self {
        self.approval = Approval::Mailbox(review);
        self
    }
}

pub(super) fn bound<'a>(s: Subject<'a>, spec: &Spec) -> Result<MailboxChange<'a>> {
    let Approval::Mailbox(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let (id, account, change) = review.binding.ok_or(ContractError::Intent)?;
    consent(id == spec.key && account == s.account() && same_fields(s.fields, review.fields))?;
    Ok(change)
}

fn same_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|item| {
            let Some(other) = input::find(expected, item.field.location, item.field.name) else {
                return false;
            };
            if matches!(item.field.name, "password" | "new_password")
                && !matches!(item.part, Part::Null)
            {
                // No secret copy or value comparison, including in nested batches.
                matches!((&item.part, other), (Part::Text(x),Part::Text(y)) if core::ptr::eq(*x,*y))
            } else {
                same(&item.part, other)
            }
        })
}

fn same(a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Signed(x), Part::Signed(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Null, Part::Null) => true,
        (Part::Object(x), Part::Object(y)) => same_fields(x, y),
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(l, r)| same(l, r))
        }
        _ => false,
    }
}
