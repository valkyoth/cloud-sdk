use super::*;
use crate::identity::ResourceName;
use alloc::format;

mod billing;
mod budgets;
mod catalog;
mod failures;
mod partner;

const ID: &str = "33333333-3333-4333-8333-333333333333";
const OTHER: &str = "44444444-4444-4444-8444-444444444444";
const EUR: &str = r#"{"currency_code":"EUR","units":"120","nanos":0}"#;

fn owner() -> OrganizationId<'static> {
    ok(OrganizationId::new(ORG))
}

fn name(id: &'static str) -> ResourceName<'static> {
    ok(ResourceName::new(id))
}

fn financial() -> Case<'static> {
    Case {
        intent: Intent::default()
            .sensitive()
            .invoice_currency(owner(), ok(CurrencyCode::new("EUR"))),
        ..Case::default()
    }
}

fn target(cx: Case<'static>, id: &'static str) -> Case<'static> {
    Case {
        intent: cx.intent.billing_target(owner(), name(id)),
        ..cx
    }
}
