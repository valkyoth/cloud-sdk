//! Borrow the independently approved request and never retain a second copy
//! of an authorization code, credential, contact record or signed zone.
use super::*;
use crate::control::execute::PlanCost;

/// Additional reviewed intent for one global DNS or registrar operation.
/// Neither an execution permit nor proof of remote resource state.
#[derive(Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DnsChange {
    /// Read the records of a zone or a specific archived version.
    Inspect,
    /// Export the current zone in a JSON File.
    Export,
    /// Retrieve a TSIG key, authorization code or TLS key material.
    ReadSecret,
    /// Create a new DNS zone.
    CreateZone,
    /// Copy into a new zone only.
    Clone,
    /// Overwrite a destination zone.
    Overwrite,
    /// Permanently delete a zone and its records.
    DeleteZone,
    /// Rename the reviewed zone.
    Rename,
    /// Reload records and update the SOA serial.
    Refresh,
    /// Refresh with explicit recreation of a zone or subzone.
    Recreate,
    /// Change the nameservers and glue.
    Delegate,
    /// Apply the reviewed, ordered list of RR changes.
    Edit,
    /// Remove every record.
    Clear,
    /// Replace the zone from BIND content.
    Import,
    /// Replace the zone via a provider-initiated AXFR.
    Axfr,
    /// Replace the zone from the specified third-party provider.
    ProviderImport,
    /// Restore and activate a specific zone version.
    Restore,
    /// Create or retrieve a TLS certificate.
    Issue,
    /// Permanently remove a TLS certificate.
    DeleteCertificate,
    /// Permanently remove the zone transfer key.
    DeleteTsig,
    /// Ask Scaleway to enable DNSSEC.
    EnableDnssec,
    /// Disable DNSSEC.
    DisableDnssec,
    /// Review contact compatibility.
    CheckContacts,
    /// Create a registrar contact.
    CreateContact,
    /// Edit a registrar contact.
    UpdateContact,
    /// Change domain contact assignments.
    AssignContacts,
    /// Add glue for a child host.
    CreateHost,
    /// Replace glue for a child host.
    UpdateHost,
    /// Remove a child host.
    DeleteHost,
    /// Register an externally managed domain.
    Register,
    /// Remove an external registration.
    RemoveExternal,
    /// Purchase domains.
    Buy,
    /// Renew at the ordinary price.
    Renew,
    /// Renew with the explicit late surcharge.
    LateRenew,
    /// Enter a recurring renewal arrangement.
    AutoRenew,
    /// Stop automatic renewal.
    StopRenewal,
    /// Lock transfer out.
    Lock,
    /// Unlock transfer out and authorization-code retrieval.
    Unlock,
    /// Transfer one or more domains to Scaleway.
    Transfer,
    /// Explicit new attempt after a failed inbound transfer.
    Retry,
    /// Transfer ownership to a new registrant.
    Trade,
}

/// Independent observations made in the bound account before approval.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum DnsEvidence<'a> {
    /// No additional observation.
    #[default]
    None,
    /// Verified ownership and current nameserver selection.
    Zone {
        /// Full canonical zone.
        zone: &'a str,
        /// True only when the default Scaleway delegation is in use.
        scaleway_ns: bool,
    },
    /// A managed parent using default nameservers in the same project.
    /// The intended child was independently confirmed absent.
    Parent {
        /// Full canonical zone containing the new child.
        zone: &'a str,
    },
    /// A listed zone version, associated independently with its parent.
    Version {
        /// Parent zone.
        zone: &'a str,
        /// Listed immutable version.
        id: ResourceId<'a>,
    },
    /// Registrar, DNSSEC and transfer status checked independently.
    Domain {
        /// Canonical domain.
        domain: &'a str,
        /// The registrar is not Scaleway.
        external: bool,
        /// The authoritative nameservers are managed by Scaleway.
        scaleway_ns: bool,
        /// Current TLD supports DNSSEC.
        dnssec_supported: bool,
        /// Current DNSSEC state, not a pending change.
        dnssec_enabled: bool,
        /// Current transfer-out lock state.
        transfer_locked: bool,
        /// True only for an active automatic renewal arrangement.
        auto_renew: bool,
    },
    /// Terminal inbound transfer and task, checked before a new paid retry.
    FailedTransfer {
        /// Domain matching both observations.
        domain: &'a str,
        /// Transfer ID.
        transfer: ResourceId<'a>,
        /// Associated task ID.
        task: ResourceId<'a>,
        /// Observed transfer error status.
        status: &'a str,
    },
}

/// Exact borrowed operation approval. The default does not authorize anything.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct DnsReview<'a> {
    pub(super) binding: Option<(AccountScope<'a>, DnsChange)>,
    pub(super) operation: &'static str,
    fields: &'a [Assigned<'a>],
    pub(super) evidence: DnsEvidence<'a>,
    pub(super) offers: &'a [DnsOffer<'a>],
    pub(super) charge: Option<PlanCost>,
    pub(super) publish: bool,
    pub(super) resale: bool,
    pub(super) recurring: bool,
    pub(super) update_owner: bool,
    pub(super) change_ds: bool,
    pub(super) replace: bool,
    pub(super) clear: bool,
    pub(super) create: bool,
    pub(super) serial: bool,
    pub(super) probes: bool,
    pub(super) extended: bool,
    pub(super) no_tsig: bool,
}

impl<'a> DnsReview<'a> {
    /// Bind an independently approved record. Include all optional fields,
    /// exact assignments, choices, array order, account and operation.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        change: DnsChange,
        expected: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((account, change)),
            operation: O::ID,
            fields: &expected.values,
            ..Self::default()
        }
    }

    /// Replace independent facts for this operation.
    pub const fn evidence(mut self, value: DnsEvidence<'a>) -> Self {
        self.evidence = value;
        self
    }

    /// Accept disclosure through WHOIS when explicitly requested.
    pub const fn publish_contact(mut self) -> Self {
        self.publish = true;
        self
    }

    /// Accept the selected resale setting independently of WHOIS publication.
    pub const fn allow_resale(mut self) -> Self {
        self.resale = true;
        self
    }

    /// Accept automatic recurring renewal charges.
    pub const fn recurring(mut self) -> Self {
        self.recurring = true;
        self
    }

    /// Accept a payment-triggered contact update even if registration fails.
    pub const fn update_owner_on_payment(mut self) -> Self {
        self.update_owner = true;
        self
    }

    /// Confirm independent parent DS coordination at an external registrar
    /// or when changing DNSSEC or delegation. Does not publish a DS record.
    pub const fn coordinate_ds(mut self) -> Self {
        self.change_ds = true;
        self
    }

    /// Accept replacement or removal of identified records.
    pub const fn replace_records(mut self) -> Self {
        self.replace = true;
        self
    }

    /// Accept an explicit clear in the ordered change set.
    pub const fn clear_records(mut self) -> Self {
        self.clear = true;
        self
    }

    /// Allow the update to create a missing DNS zone.
    pub const fn allow_creation(mut self) -> Self {
        self.create = true;
        self
    }

    /// Accept a caller-supplied serial instead of automatic increment.
    pub const fn override_serial(mut self) -> Self {
        self.serial = true;
        self
    }

    /// Accept provider-operated HTTP health checks against the approved hosts.
    pub const fn provider_checks(mut self) -> Self {
        self.probes = true;
        self
    }

    /// Accept GeoIP or weighted configuration present in the schema but
    /// outside the documented dynamic examples. Verify availability first.
    pub const fn schema_routing(mut self) -> Self {
        self.extended = true;
        self
    }

    /// Confirm the independently authorized AXFR source does not require TSIG.
    pub const fn without_tsig(mut self) -> Self {
        self.no_tsig = true;
        self
    }

    pub(super) fn zone(&self, expected: &str, defaults: bool) -> Result<()> {
        let DnsEvidence::Zone { zone, scaleway_ns } = self.evidence else {
            return Err(ContractError::Intent);
        };
        if expected != zone {
            return Err(ContractError::Scope);
        }
        consent(!defaults || scaleway_ns)
    }

    pub(super) fn version(&self, id: &str) -> Result<&'a str> {
        let DnsEvidence::Version { zone, id: reviewed } = self.evidence else {
            return Err(ContractError::Intent);
        };
        if id != reviewed.as_str() {
            return Err(ContractError::Scope);
        }
        names::domain(zone)?;
        Ok(zone)
    }
}

impl<'a> Intent<'a> {
    /// Replace all earlier product approvals with this one DNS decision.
    pub const fn review_dns(mut self, review: &'a DnsReview<'a>) -> Self {
        self.approval = Approval::Dns(review);
        self
    }
}

pub(super) fn current<'a>(s: Subject<'a>) -> Result<&'a DnsReview<'a>> {
    let Approval::Dns(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(review)
}

pub(super) fn require<'a>(
    s: Subject<'a>,
    spec: &Spec,
    change: DnsChange,
) -> Result<&'a DnsReview<'a>> {
    let review = current(s)?;
    consent(
        review.binding == Some((s.account(), change))
            && review.operation == spec.key
            && equal_fields(s.fields, review.fields),
    )?;
    if matches!(
        spec.risk,
        Risk::BillableMutation | Risk::BillableDestructive
    ) {
        offers::verify(s, review, change)?;
    } else {
        consent(review.charge.is_none())?;
    }
    Ok(review)
}

fn equal_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|field| {
            input::find(expected, field.field.location, field.field.name)
                .is_some_and(|p| same_part(field.field.name, &field.part, p))
        })
}

// Input names are sealed; new value kinds cannot silently acquire approval.
fn same_part(name: &str, a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Text(x), Part::Text(y))
            if matches!(
                name,
                "auth_code" | "key" | "token" | "pin" | "code_auth_afnic" | "answer"
            ) =>
        {
            core::ptr::eq(*x, *y)
        }
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Signed(x), Part::Signed(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Null, Part::Null) => true,
        (Part::Object(x), Part::Object(y)) => equal_fields(x, y),
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(m, n)| same_part(name, m, n))
        }
        _ => false,
    }
}
