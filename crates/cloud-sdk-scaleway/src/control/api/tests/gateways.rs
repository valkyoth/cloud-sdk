use super::super::vpc_gw::v2::api::*;
use super::*;
use crate::identity::{ResourceId, Zone};
use alloc::format;

mod checks;
mod public;
mod rules;

const ROOT: &str = "/vpc-gw/v2/zones/fr-par-1";
const G: &str = "33333333-3333-4333-8333-333333333333";
const NET: &str = "44444444-4444-4444-8444-444444444444";
const IP_ID: &str = "55555555-5555-4555-8555-555555555555";
const LINK: &str = "66666666-6666-4666-8666-666666666666";
const RULE: &str = "77777777-7777-4777-8777-777777777777";

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default().sensitive(),
    }
}

fn id(value: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(value))
}

fn review<O: Operation>(target: Option<&'static str>) -> GatewayReview<'static> {
    GatewayReview::new::<O>(ok(ProjectId::new(PROJECT)), Zone::FrPar1, target.map(id))
}

fn approved(review: GatewayReview<'static>) -> Case<'static> {
    Case {
        intent: cx().intent.public_gateway(review),
        ..cx()
    }
}

fn gateway() -> alloc::string::String {
    format!(
        r#"{{"id":"{G}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"edge","status":"running","type":"VPC-GW-S","zone":"fr-par-1","smtp_enabled":false,"bastion_enabled":false,"routing_type":"vpc"}}"#
    )
}

fn network() -> alloc::string::String {
    format!(
        r#"{{"id":"{LINK}","gateway_id":"{G}","private_network_id":"{NET}","ipam_ip_id":"{IP_ID}","status":"ready","masquerade_enabled":true,"push_default_route":true,"zone":"fr-par-1"}}"#
    )
}
