use super::*;
use crate::identity::{OrganizationId, ResourceName};
use crate::wire::{json::Kind, scalar::Timestamp};
use cloud_sdk::operation::CurrencyCode;

mod billing;
mod budgets;
mod catalog;
mod partner;

#[derive(Clone, Copy)]
struct BillingTarget<'a> {
    org: OrganizationId<'a>,
    id: ResourceName<'a>,
    reviewed_alerts: Option<u32>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Eligibility<'a> {
    #[default]
    None,
    Electronic(OrganizationId<'a>),
    Coupon(OrganizationId<'a>, &'a str),
    Partner(OrganizationId<'a>, Option<OrganizationId<'a>>),
}

/// Independently reviewed commercial evidence. Never format these values.
#[derive(Clone, Copy, Default)]
pub(super) struct Commercial<'a> {
    currency: Option<(OrganizationId<'a>, CurrencyCode)>,
    target: Option<BillingTarget<'a>>,
    eligibility: Eligibility<'a>,
    terms: bool,
}

impl<'a> Intent<'a> {
    fn commercial(self) -> Commercial<'a> {
        match self.approval {
            Approval::Commercial(evidence) => evidence,
            _ => Commercial::default(),
        }
    }

    fn financial(self) -> Commercial<'a> {
        let current = self.commercial();
        if matches!(
            current.eligibility,
            Eligibility::Coupon(..) | Eligibility::Partner(..)
        ) {
            return Commercial {
                currency: current.currency,
                ..Commercial::default()
            };
        }
        current
    }

    /// Accept terms for the currently reviewed coupon, partner relationship or
    /// electronic invoice eligibility. A different relationship resets this choice.
    pub fn accept_commercial_terms(mut self) -> Self {
        let mut current = self.commercial();
        current.terms = current.eligibility != Eligibility::None;
        self.approval = Approval::Commercial(current);
        self
    }

    /// Confirm the invoicing currency from a trusted source, not a quoted price.
    /// Required for SDK budgets and their alerts. Money replies must agree.
    pub fn invoice_currency(mut self, org: OrganizationId<'a>, code: CurrencyCode) -> Self {
        self.approval = Approval::Commercial(Commercial {
            currency: Some((org, code)),
            ..self.financial()
        });
        self
    }

    /// Confirm independent ownership of the exact invoice, budget, alert,
    /// notification or electronic address. For a child creation, give the
    /// parent's ID. An ID in a path alone is not ownership evidence.
    /// Replacing the target discards any previous budget review.
    pub fn billing_target(mut self, org: OrganizationId<'a>, id: ResourceName<'a>) -> Self {
        let mut current = self.financial();
        current.target = Some(BillingTarget {
            org,
            id,
            reviewed_alerts: None,
        });
        self.approval = Approval::Commercial(current);
        self
    }

    /// Confirm a fresh alert count and the impact on all alerts for this
    /// budget. Required to add an alert, update the shared budget or remove
    /// it together with its alerts. Also supplies the billing target.
    pub fn budget_review(
        mut self,
        org: OrganizationId<'a>,
        id: ResourceName<'a>,
        count: u32,
    ) -> Self {
        let mut current = Commercial {
            currency: self.commercial().currency,
            ..Commercial::default()
        };
        current.target = Some(BillingTarget {
            org,
            id,
            reviewed_alerts: Some(count),
        });
        self.approval = Approval::Commercial(current);
        self
    }

    /// Confirm eligibility for electronic invoicing in this organization.
    /// This does not grant budget access or authorize address changes.
    pub fn electronic_billing(mut self, org: OrganizationId<'a>) -> Self {
        self.approval = Approval::Commercial(Commercial {
            eligibility: Eligibility::Electronic(org),
            currency: self.commercial().currency,
            ..Commercial::default()
        });
        self
    }

    /// Confirm eligibility and one-time use of this exact coupon. Also review
    /// the terms with `accept_commercial_terms`. The code is sensitive query data.
    pub fn redeem_coupon(mut self, org: OrganizationId<'a>, code: &'a str) -> Self {
        self.approval = Approval::Commercial(Commercial {
            eligibility: Eligibility::Coupon(org, code),
            currency: self.commercial().currency,
            ..Commercial::default()
        });
        self
    }

    /// Attest to official Partner access and the exact customer relationship.
    /// `None` admits only listing or creating customers under the partner's
    /// own organization. Use `Some(customer)` for a single managed customer
    /// and bind the control destination to that customer.
    pub fn partner_access(
        mut self,
        partner: OrganizationId<'a>,
        customer: Option<OrganizationId<'a>>,
    ) -> Self {
        self.approval = Approval::Commercial(Commercial {
            eligibility: Eligibility::Partner(partner, customer),
            ..Commercial::default()
        });
        self
    }

    pub(in crate::control::api) fn reviewed_currency(self) -> Option<CurrencyCode> {
        self.commercial().currency.map(|(_, code)| code)
    }
}

pub(super) fn request(subject: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let service = spec.service.as_str();
    if !matches!(
        service,
        "billing" | "partner" | "marketplace" | "product-catalog"
    ) {
        return Err(ContractError::Route);
    }
    let action = spec.key.rsplit('/').next().ok_or(ContractError::Route)?;
    if spec.method == Method::Patch
        && !subject
            .fields
            .iter()
            .any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for field in subject.fields {
        match &field.part {
            Part::Text(value) => {
                valid_text(value)?;
                if field.field.location == Location::Path {
                    segment(value)?;
                }
            }
            Part::Array(values) => {
                // Bound repeated selectors and notification fanout before matching replies.
                if values.len() > 100 {
                    return Err(ContractError::Limit);
                }
                if values.is_empty() {
                    return Err(ContractError::Missing);
                }
                for value in values {
                    valid_text(value.text()?)?;
                }
            }
            _ => {}
        }
    }
    match service {
        "billing" => billing::request(subject, spec, action, intent),
        "partner" => partner::request(subject, spec, action, intent),
        _ => catalog::request(subject, action),
    }
}

pub(super) fn response(subject: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let action = spec.key.rsplit('/').next().ok_or(ContractError::Route)?;
    match spec.service.as_str() {
        "billing" if spec.version == ApiVersion::V2 => budgets::response(subject, action, data),
        "billing" => billing::response(subject, action, data),
        "partner" => partner::response(subject, action, data),
        "marketplace" | "product-catalog" => catalog::response(subject, action, data),
        _ => Err(ContractError::Route),
    }
}

fn organization(subject: Subject<'_>) -> Result<OrganizationId<'_>> {
    match subject.account() {
        AccountScope::Organization(id) => Ok(id),
        _ => Err(ContractError::Scope),
    }
}

fn valid_text(value: &str) -> Result<()> {
    if value.len() > 4096 {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn segment(value: &str) -> Result<()> {
    ResourceName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn required_text<'a>(item: &'a Value, key: &str) -> Result<&'a Value> {
    let value = item.required(key)?;
    value.with_text(valid_text)??;
    Ok(value)
}

fn check_org(subject: Subject<'_>, item: &Value) -> Result<()> {
    let org = subject
        .account()
        .organization()
        .ok_or(ContractError::Scope)?;
    equal(item.required("organization_id")?, org.as_str())
}

fn selected(subject: Subject<'_>, field: &str, item: &Value, name: &str) -> Result<()> {
    match subject.get(field) {
        None => Ok(()),
        Some(Part::Array(items)) => {
            let actual = item.required(name)?;
            if !items.iter().any(|part| echo(actual, part).is_ok()) {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        Some(Part::Bool(expected)) => {
            if item.required(name)?.boolean()? != *expected {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        Some(expected) => echo(item.required(name)?, expected),
    }
}

fn require_selector(subject: Subject<'_>, names: &[&str]) -> Result<()> {
    if !names.iter().any(|name| subject.get(name).is_some()) {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn input_time(subject: Subject<'_>, name: &str) -> Result<Option<Timestamp>> {
    subject
        .get(name)
        .map(|part| Ok(Timestamp::parse(part.text()?)?))
        .transpose()
}

fn time(item: &Value, name: &str) -> Result<Option<Timestamp>> {
    match item.get(name)? {
        None => Ok(None),
        Some(value) if value.kind() == Kind::Null => Ok(None),
        Some(value) => Ok(Some(value.with_text(Timestamp::parse)??)),
    }
}

fn dates(start: Option<Timestamp>, stop: Option<Timestamp>) -> Result<()> {
    if let (Some(a), Some(b)) = (start, stop)
        && a >= b
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn email(value: &str) -> Result<()> {
    if value.len() > 254
        || value.contains(char::is_whitespace)
        || !value.split_once('@').is_some_and(|(local, host)| {
            !local.is_empty() && !host.is_empty() && !host.contains('@')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
