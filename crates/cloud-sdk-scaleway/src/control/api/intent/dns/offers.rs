//! Independently reviewed whole-order amounts, never inferred from paths.
use super::*;
use crate::control::execute::{Approval as Charge, Decision, PlanCost, PlanError, RemoteState};
use crate::workflow::WorkflowError;
use cloud_sdk::operation::CurrencyCode;

/// One domain's total price in the order's common scaled currency units.
/// Use an independent quote for the entire requested term, including fees.
#[derive(Clone, Copy)]
#[must_use]
pub struct DnsOffer<'a> {
    pub(super) domain: &'a str,
    change: DnsChange,
    amount: u128,
    years: Option<(u32, u32)>,
    pub(super) no_code: bool,
    pub(super) no_contact: bool,
}

impl<'a> DnsOffer<'a> {
    /// Bind one reviewed domain and the precise billable action.
    pub const fn new(domain: &'a str, change: DnsChange, amount: u128) -> Self {
        Self {
            domain,
            change,
            amount,
            years: None,
            no_code: false,
            no_contact: false,
        }
    }

    /// Supply the applicable TLD minimum and the lower of the TLD maximum
    /// and the maximum remaining renewal duration observed for this domain.
    pub const fn years(mut self, min: u32, max: u32) -> Self {
        self.years = Some((min, max));
        self
    }

    /// Independently checked transfer procedure without an authorization code.
    pub const fn without_auth_code(mut self) -> Self {
        self.no_code = true;
        self
    }

    /// Independently checked TLD permission for a transfer without contacts.
    pub const fn without_contacts(mut self) -> Self {
        self.no_contact = true;
        self
    }
}

impl<'a> DnsReview<'a> {
    /// Confirm one quote per domain, in request order. No currency conversion,
    /// rounding, inferred TLD defaults or unbounded ongoing spend.
    pub fn priced(
        mut self,
        offers: &'a [DnsOffer<'a>],
        currency: CurrencyCode,
        scale: u8,
        ceiling: u128,
    ) -> Result<Self> {
        nonempty(offers.len(), 100)?;
        if scale > 9 {
            return Err(ContractError::Value);
        }
        let mut total = 0_u128;
        for (i, offer) in offers.iter().enumerate() {
            names::domain(offer.domain)?;
            if prior(offers, i)?
                .iter()
                .any(|old| old.domain == offer.domain)
            {
                return Err(ContractError::Duplicate);
            }
            if offer.amount == 0 {
                return Err(ContractError::Value);
            }
            total = total
                .checked_add(offer.amount)
                .ok_or(ContractError::Limit)?;
        }
        self.charge =
            Some(PlanCost::new(currency, scale, total, ceiling).map_err(|_| ContractError::Limit)?);
        self.offers = offers;
        Ok(self)
    }

    /// Exact price and ceiling required on the independent workflow decision.
    pub const fn cost(&self) -> Option<PlanCost> {
        self.charge
    }
}

pub(super) fn verify(s: Subject<'_>, review: &DnsReview<'_>, change: DnsChange) -> Result<()> {
    consent(review.charge.is_some())?;
    let fields = Fields(s.fields);
    let list = fields.get("domains").map(Fields::array).transpose()?;
    let count = list.map_or(1, <[Part<'_>]>::len);
    consent(count == review.offers.len())?;
    for (i, offer) in review.offers.iter().enumerate() {
        let domain = if let Some(values) = list {
            let part = values.get(i).ok_or(ContractError::Missing)?;
            if change == DnsChange::Transfer {
                Fields::object(part)?.text("domain")?
            } else {
                part.text()?
            }
        } else {
            s.get("domain").ok_or(ContractError::Missing)?.text()?
        };
        consent(domain == offer.domain && change == offer.change)?;
        if matches!(
            change,
            DnsChange::Buy | DnsChange::Renew | DnsChange::LateRenew
        ) {
            let (min, max) = offer.years.ok_or(ContractError::Intent)?;
            let years = fields.number("duration_in_years")?;
            if min == 0 || !(u64::from(min)..=u64::from(max)).contains(&years) {
                return Err(ContractError::Limit);
            }
        }
        if change != DnsChange::Transfer && (offer.no_contact || offer.no_code) {
            return Err(ContractError::Intent);
        }
    }
    Ok(())
}

impl Subject<'_> {
    /// Require exactly the reviewed price. A clone with overwrite enabled
    /// also needs a fresh state check even though the row is a mutation.
    pub(in crate::control::api) fn check_dns_cost(
        self,
        spec: &Spec,
        decision: &Decision<'_>,
    ) -> core::result::Result<(), PlanError> {
        if spec.owner != 59 {
            return Ok(());
        }
        let wrong = PlanError::Workflow(WorkflowError::WrongApproval);
        if spec.key == "domain/v2beta1/Api/CloneDNSZone"
            && matches!(self.get("overwrite"), Some(Part::Bool(true)))
            && !matches!(
                decision,
                Decision::Confirm {
                    remote: RemoteState::Satisfied,
                    ..
                }
            )
        {
            return Err(wrong);
        }
        if !matches!(
            spec.risk,
            Risk::BillableMutation | Risk::BillableDestructive
        ) {
            return Ok(());
        }
        let (Approval::Dns(review), Decision::Confirm { approval, .. }) =
            (self.intent.approval, decision)
        else {
            return Err(wrong);
        };
        match (spec.risk, approval) {
            (Risk::BillableMutation, Charge::BillableMutation(cost))
            | (Risk::BillableDestructive, Charge::BillableDestructive(cost))
                if review.cost() == Some(*cost) =>
            {
                Ok(())
            }
            _ => Err(wrong),
        }
    }
}
