use super::iam::{rejected_exchange, rejected_reply};
use super::*;
use crate::control::iam::v1alpha1::api::*;
use crate::identity::ResourceId;
use crate::wire::scalar::Timestamp;
use alloc::{format, string::String};

mod inventory;
mod keys;
mod organization;
mod policy;
mod saml;
mod scim;

const USER: &str = "33333333-3333-4333-8333-333333333333";
const APP: &str = "44444444-4444-4444-8444-444444444444";
const POLICY: &str = "55555555-5555-4555-8555-555555555555";
const OTHER: &str = "66666666-6666-4666-8666-666666666666";
const FIRST: &str = "2024-06-01T00:00:00Z";
const LAST: &str = "2024-06-02T00:00:00Z";

fn rid(id: &str) -> ResourceId<'_> {
    ok(ResourceId::new(id))
}

fn read() -> Case<'static> {
    Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn review(change: IamSecurity<'_>) -> Case<'_> {
    Case {
        intent: read()
            .intent
            .iam_security(ok(OrganizationId::new(ORG)), change),
        ..read()
    }
}

fn recovery(change: IamSecurity<'_>) -> Case<'_> {
    let cx = review(change);
    Case {
        intent: cx.intent.iam_recovery(ok(OrganizationId::new(ORG))),
        ..cx
    }
}
