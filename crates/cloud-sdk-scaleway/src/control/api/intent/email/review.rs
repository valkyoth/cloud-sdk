use super::*;
use crate::identity::MessagingArn;
use crate::wire::scalar::Duration;

/// Independently approved delivery envelope for a single transactional message.
/// Do not construct this by echoing untrusted message data. The separate
/// execution permit covers the entire request, including content and attachments.
#[derive(Clone, Copy, Default)]
pub struct Envelope<'a> {
    /// Exact sender on a freshly checked domain in the selected project.
    pub from: &'a str,
    /// Ordered primary recipients. At least one is required.
    pub to: &'a [&'a str],
    /// Ordered visible copies.
    pub cc: &'a [&'a str],
    /// Ordered hidden copies.
    pub bcc: &'a [&'a str],
    /// Exact subject.
    pub subject: &'a str,
    /// Only this single reply mailbox, or no Reply-To header.
    pub reply_to: Option<&'a str>,
    /// Independent review time and exact latest delivery time, or no deadline.
    /// Use a permit that expires before the deadline. The SDK has no wall clock.
    pub deadline: Option<(Timestamp, Timestamp)>,
}

/// TEM v1alpha1 evidence for one operation. Use fresh checked reads, not a
/// previous write result. This does not substitute for checking ownership,
/// freshness, cost, IAM, suppression and recipient consent before dispatch.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum EmailReview<'a> {
    /// No approval. Cannot authorize any operation requiring evidence.
    #[default]
    None,
    /// Bind a domain-only response or filter to a project and domain.
    Domain(&'a ControlResponse<GetDomain>),
    /// Register the owned domain, optionally changing its DNS zone.
    Register {
        /// Approved project.
        project: ProjectId<'a>,
        /// Approved domain name.
        name: &'a str,
        /// Allow automatic DNS management only if true.
        autoconfig: bool,
        /// Exact decision on deprecated terms acceptance; None means omit.
        accept_tos: Option<bool>,
    },
    /// Initiate an asynchronous DNS verification, not approval of its result.
    Verify(&'a ControlResponse<GetDomain>),
    /// Change automatic DNS management.
    Configure {
        /// Domain to change.
        domain: &'a ControlResponse<GetDomain>,
        /// Desired automatic configuration.
        enabled: bool,
    },
    /// Permanently revoke this domain, discarding the DKIM private key.
    Revoke(&'a ControlResponse<GetDomain>),
    /// Deliver one transactional message to precisely this audience.
    Send {
        /// Checked sender domain.
        domain: &'a ControlResponse<GetDomain>,
        /// Independently reviewed recipients and sender.
        envelope: &'a Envelope<'a>,
    },
    /// Attempt cancellation of this not-yet-final email.
    Cancel(&'a ControlResponse<GetEmail>),
    /// Suppress delivery to the approved set of mailboxes.
    Suppress {
        /// Domain whose blocklists will change.
        domain: &'a ControlResponse<GetDomain>,
        /// Exact ordered list.
        emails: &'a [&'a str],
        /// Approved blocklist type.
        kind: &'a str,
    },
    /// Permit delivery again for this exact blocklist entry.
    Unblock {
        /// Domain owning the entry.
        domain: &'a ControlResponse<GetDomain>,
        /// Page containing the entry.
        page: &'a ControlResponse<ListBlocklists>,
        /// Approved entry identity.
        id: ResourceId<'a>,
        /// Mailbox affected.
        email: &'a str,
        /// True for a manual block, false to lift an automatic suppression.
        custom: bool,
    },
    /// Publish these events for a domain.
    Publish {
        /// Domain producing events.
        domain: &'a ControlResponse<GetDomain>,
        /// Exact Scaleway SNS topic.
        topic: MessagingArn<'a>,
        /// Complete list of event types.
        events: &'a [&'a str],
    },
    /// Change a webhook, including the resulting disclosure even on a rename.
    ChangeWebhook {
        /// Current webhook and deployment scope.
        current: &'a ControlResponse<GetWebhook>,
        /// Resulting topic, including if unchanged.
        topic: MessagingArn<'a>,
        /// Resulting event types, including if unchanged.
        events: &'a [&'a str],
    },
    /// Permanently remove this webhook.
    DeleteWebhook(&'a ControlResponse<GetWebhook>),
    /// Inspect events from this webhook, including sensitive payloads.
    Events(&'a ControlResponse<GetWebhook>),
    /// Change delivery of periodic reports.
    Reports {
        /// Project independently checked against the settings request path.
        project: ProjectId<'a>,
        /// Current schedule from that project. The settings body lacks an ID.
        current: &'a ControlResponse<GetProjectSettings>,
        /// Effective enabled state after applying the partial update.
        enabled: bool,
    },
    /// Change offer, acknowledging the exact advertised commitment.
    Subscribe {
        /// Project whose billing changes.
        project: ProjectId<'a>,
        /// Current public offer catalog.
        catalog: &'a ControlResponse<ListOffers>,
        /// Approved name.
        name: &'a str,
        /// Advertised commitment, or None only for an explicitly null duration.
        commitment: Option<Duration>,
    },
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with TEM evidence. Handling
    /// private data also requires [`Intent::sensitive`].
    pub const fn email(mut self, review: &'a EmailReview<'a>) -> Self {
        self.approval = Approval::Email(review);
        self
    }
}

pub(super) fn review(s: Subject<'_>) -> Result<EmailReview<'_>> {
    let Approval::Email(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(*review)
}
