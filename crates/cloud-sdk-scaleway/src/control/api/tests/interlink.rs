use super::super::{interlink::v1beta1::api as link, s2s_vpn::v1alpha1::api as vpn};
use super::*;
use crate::identity::{Region, ResourceId, Zone};
use alloc::{format, string::String};

mod checks;
mod connections;
mod gateways;
mod links;
mod policies;

const INTERLINK: &str = "/interlink/v1beta1/regions/fr-par";
const VPN: &str = "/s2s-vpn/v1alpha1/regions/fr-par";
const POP: &str = "33333333-3333-4333-8333-333333333333";
const PARTNER: &str = "44444444-4444-4444-8444-444444444444";
const LINE: &str = "55555555-5555-4555-8555-555555555555";
const LINK: &str = "66666666-6666-4666-8666-666666666666";
const POLICY: &str = "77777777-7777-4777-8777-777777777777";
const NETWORK: &str = "88888888-8888-4888-8888-888888888888";
const GATEWAY: &str = "99999999-9999-4999-8999-999999999999";
const CUSTOMER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const TUNNEL: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const REFERENCE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const IP: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn id(value: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(value))
}

fn review<O: Operation>(target: Option<&'static str>) -> InterlinkReview<'static> {
    InterlinkReview::new::<O>(ok(ProjectId::new(PROJECT)), Region::FrPar, target.map(id))
}

fn approved<'a>(r: &'a InterlinkReview<'a>) -> Case<'a> {
    Case {
        intent: cx().intent.connectivity(r),
        ..cx()
    }
}

fn identity(resource: &str) -> String {
    format!(
        r#""id":"{resource}","name":"edge","project_id":"{PROJECT}","organization_id":"{ORG}","region":"fr-par""#
    )
}

fn page(field: &str, item: &str) -> String {
    format!(r#"{{"{field}":[{item}],"total_count":"1"}}"#)
}
