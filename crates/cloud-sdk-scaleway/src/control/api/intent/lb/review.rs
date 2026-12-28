//! Evidence scoped to one zonal LB mutation.
use super::*;
use crate::control::lb::v1::zoned::RouteMatchInput;

/// Consequence reviewed for this exact Load Balancer request. Not a permit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LbChange {
    /// Create a charged balancer or flexible address.
    Provision,
    /// Migrate the balancer to another commercial offer.
    Resize,
    /// Change metadata or a certificate's name.
    Configure,
    /// Introduce a listener, network attachment, route, ACL or origin.
    Add,
    /// Replace configuration, including omitted fields and old membership.
    Replace,
    /// Remove every ACL or every backend server from a set.
    Clear,
    /// Remove one resource, relation, or selected pool members.
    Remove,
    /// Delete the balancer but retain flexible addresses.
    DeleteKeepingIps,
    /// Delete the balancer and its flexible addresses.
    DeleteReleasingIps,
    /// Release a standalone flexible address.
    ReleaseIp,
    /// Transfer a flexible address to IPAM.
    Transfer,
    /// Activate a regional IPAM address on a different balancer.
    Failover,
    /// Request managed certificate issuance for the reviewed names.
    Issue,
    /// Upload the complete reviewed chain, including the private key.
    Import,
    /// Add or replace a notification destination, or subscribe it.
    Notify,
}

/// A fresh, independently verified snapshot of one frontend's routes.
///
/// Include every page. For an update include the current route too. Both
/// resources must be in the reviewed account and zone. The service remains
/// responsible for concurrency control and authorization.
#[derive(Clone, Copy)]
pub struct LbRoutes<'a> {
    /// Frontend whose complete route list was reviewed.
    pub frontend: ResourceId<'a>,
    /// Current parent of the frontend.
    pub frontend_lb: ResourceId<'a>,
    /// Proposed target backend.
    pub backend: ResourceId<'a>,
    /// Current parent of the backend.
    pub backend_lb: ResourceId<'a>,
    /// Reviewed frontend traffic mode: `http` or `tcp`.
    pub protocol: &'a str,
    /// Observed IDs and selectors, rebuilt with the generated match type.
    pub existing: &'a [(ResourceId<'a>, &'a Record<'a, RouteMatchInput>)],
}

/// Borrowed evidence. The default has no authority. Never logs field values.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct LbReview<'a> {
    binding: Option<(AccountScope<'a>, Zone, LbChange)>,
    operation: &'static str,
    fields: &'a [Assigned<'a>],
    pub(super) routes: Option<&'a LbRoutes<'a>>,
    traffic: bool,
    pub(super) weaker_tls: bool,
}

impl<'a> LbReview<'a> {
    /// Bind an independently reviewed request to an account, zone and effect.
    /// Field presence, nested values, list order and the full operation ID
    /// must match. A custom certificate must borrow the same protected input.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        zone: Zone,
        change: LbChange,
        record: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((account, zone, change)),
            operation: O::ID,
            fields: &record.values,
            ..Self::default()
        }
    }

    /// Accept possible traffic exposure, interruption or redirection.
    pub const fn traffic_change(mut self) -> Self {
        self.traffic = true;
        self
    }

    /// Accept legacy client TLS or explicitly disabled origin verification.
    pub const fn weaker_tls(mut self) -> Self {
        self.weaker_tls = true;
        self
    }

    /// Supply the current frontend route table and source/target association.
    pub const fn routes(mut self, evidence: &'a LbRoutes<'a>) -> Self {
        self.routes = Some(evidence);
        self
    }

    pub(super) fn verify(
        self,
        s: Subject<'_>,
        spec: &Spec,
        change: LbChange,
        traffic: bool,
    ) -> Result<()> {
        if self.binding != Some((s.account(), zone(s)?, change))
            || self.operation != spec.key
            || traffic && !self.traffic
            || !matches_record(self.fields, s.fields)
        {
            return Err(ContractError::Intent);
        }
        Ok(())
    }
}

impl<'a> Intent<'a> {
    /// Replace any previous product review with this exact LB decision.
    ///
    /// ```
    /// use cloud_sdk_scaleway::{
    ///     control::{ContractError, Intent, LbChange, LbReview, lb::v1::zoned::DeleteLb},
    ///     identity::{AccountScope, ProjectId, Zone},
    /// };
    /// # fn main() -> Result<(), ContractError> {
    /// let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
    ///     .map_err(|_| ContractError::Scope)?;
    /// let expected = DeleteLb::request("33333333-3333-4333-8333-333333333333", false)?;
    /// let review = LbReview::new(AccountScope::Project(project), Zone::FrPar1,
    ///     LbChange::DeleteKeepingIps, &expected).traffic_change();
    /// let intent = Intent::default().review_lb(review);
    /// // Validate the request with this intent before a separate destructive decision.
    /// # let _ = intent;
    /// # Ok(())
    /// # }
    /// ```
    pub const fn review_lb(mut self, evidence: LbReview<'a>) -> Self {
        self.approval = Approval::Lb(evidence);
        self
    }
}

// Input construction rejects duplicate fields. Compare by wire location and
// name (not setter order). Arrays are ordered. Only LB wire kinds are admitted.
fn matches_record(a: &[Assigned<'_>], b: &[Assigned<'_>]) -> bool {
    a.len() == b.len()
        && a.iter().all(|f| {
            input::find(b, f.field.location, f.field.name)
                .is_some_and(|part| matches_part(f.field.name, &f.part, part))
        })
}

fn matches_part(name: &str, a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Null, Part::Null) => true,
        (Part::Text(x), Part::Text(y)) if name == "certificate_chain" => core::ptr::eq(*x, *y),
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Signed(x), Part::Signed(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Double(x), Part::Double(y)) => x.to_bits() == y.to_bits(),
        (Part::Object(x), Part::Object(y)) => matches_record(x, y),
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| matches_part(name, p, q))
        }
        _ => false,
    }
}
