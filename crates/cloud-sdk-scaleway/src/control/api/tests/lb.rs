//! Exact offline zonal LB exchanges. All identifiers and data are synthetic.
use super::super::lb::v1::zoned::*;
use super::*;
use crate::identity::Zone;
use alloc::{format, string::String};

mod approval;
mod delivery;
mod invalid;
mod material;
mod policy;
mod pool;
mod reads;
mod resources;

const BASE: &str = "/lb/v1/zones/fr-par-1";
const LB: &str = "33333333-3333-4333-8333-333333333333";
const FRONT: &str = "44444444-4444-4444-8444-444444444444";
const BACK: &str = "55555555-5555-4555-8555-555555555555";
const CERT: &str = "66666666-6666-4666-8666-666666666666";
const IP: &str = "77777777-7777-4777-8777-777777777777";
const ACL: &str = "88888888-8888-4888-8888-888888888888";
const RULE: &str = "99999999-9999-4999-8999-999999999999";
const SUB: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const NET: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const INSTANCE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

fn zonal() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default().sensitive(),
    }
}

fn review<'a, O: Operation>(request: &'a Record<'a, O>, change: LbChange) -> LbReview<'a> {
    LbReview::new(project(), Zone::FrPar1, change, request).traffic_change()
}

fn approved(evidence: LbReview<'_>) -> Case<'_> {
    Case {
        intent: Intent::default().sensitive().review_lb(evidence),
        ..zonal()
    }
}

fn refused<O: Operation>(request: Record<'_, O>, effect: LbChange, error: ContractError) {
    approved(review(&request, effect)).rejects(&request, error);
}

fn write<'a, O: Operation>(
    effect: LbChange,
    build: impl Fn() -> Result<Record<'a, O>>,
    method: Method,
    path: &str,
    body: Option<&str>,
    output: &str,
) -> Result<()> {
    let reviewed = build()?;
    let request = build()?;
    assert_ne!(O::RISK, Risk::Read);
    zonal().rejects(&request, ContractError::Intent);
    let mut cx = approved(review(&reviewed, effect));
    if O::EXPERIMENTAL {
        cx.rejects(&request, ContractError::Intent);
        cx.intent = cx.intent.experimental();
    }
    let _ = cx.exchange(request, method, &format!("{BASE}/{path}"), body, output);
    Ok(())
}

fn lb() -> String {
    format!(
        r#"{{"id":"{LB}","name":"edge","status":"ready","project_id":"{PROJECT}","organization_id":"{ORG}","zone":"fr-par-1","region":"fr-par","tags":["live"],"srn":"srn://lb.scw.eu/zones/fr-par-1/lbs/{LB}"}}"#
    )
}

fn backend() -> String {
    format!(
        r#"{{"id":"{BACK}","lb":{{"id":"{LB}"}},"name":"web","forward_port":443,"forward_protocol":"http","forward_port_algorithm":"roundrobin","sticky_sessions":"none","pool":["192.0.2.1","2001:db8::1"]}}"#
    )
}

fn frontend() -> String {
    format!(
        r#"{{"id":"{FRONT}","lb":{{"id":"{LB}"}},"name":"web","backend":{},"inbound_port":443,"certificate_ids":["{CERT}"]}}"#,
        backend()
    )
}

fn certificate() -> String {
    format!(
        r#"{{"id":"{CERT}","lb":{{"id":"{LB}"}},"name":"site","status":"pending","type":"letsencrypt","common_name":"example.test","subject_alternative_name":["www.example.test"]}}"#
    )
}

fn subscriber() -> String {
    format!(
        r#"{{"id":"{SUB}","name":"alerts","webhook_config":{{"uri":"https://notify.example.test/hook"}}}}"#
    )
}

fn acl() -> String {
    format!(
        r#"{{"id":"{ACL}","name":"ops","index":1,"frontend":{{"id":"{FRONT}"}},"match":{{"ip_subnet":["192.0.2.0/24"]}},"action":{{"type":"allow"}}}}"#
    )
}

fn route() -> String {
    format!(
        r#"{{"id":"{RULE}","frontend_id":"{FRONT}","backend_id":"{BACK}","match":{{"host_header":"example.test"}}}}"#
    )
}

fn ip() -> String {
    format!(
        r#"{{"id":"{IP}","organization_id":"{ORG}","project_id":"{PROJECT}","ip_address":"2001:db8::1","tags":["blue"],"lb_id":null}}"#
    )
}

fn network() -> String {
    format!(
        r#"{{"lb":{{"id":"{LB}"}},"private_network_id":"{NET}","ipam_ids":["{IP}"],"status":"pending"}}"#
    )
}

fn stats() -> String {
    format!(
        r#"{{"instance_id":"{INSTANCE}","backend_id":"{BACK}","ip":"2001:db8::1","server_state":"running","last_health_check_status":"passed"}}"#
    )
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}
