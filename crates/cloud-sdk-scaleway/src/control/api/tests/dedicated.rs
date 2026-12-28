use super::super::dedibox::v1::{
    api, billing as bill, i_pv6_block as ipv6, rpn, rpn_san as san, rpn_v1 as v1, rpn_v2 as v2,
};
use super::super::vps::v1::vps as virtual_server;
use super::*;
use crate::identity::Zone;
use DedicatedAccess as Access;
use alloc::{format, string::String};

const BASE: &str = "/dedibox/v1/zones/fr-par-1";
const SERVICE: &str =
    r#"{"id":91,"resource_id":"42","provisioning_status":"ready","type":"service"}"#;
const OFFER: &str = r#"{"id":"11","name":"Server","server_info":{"disks":[{"capacity":"4096","type":"ssd"}],"cpus":[{"core_count":4,"thread_count":8}]}}"#;
const DISK: &str = r#"{"id":"81","connector":"SATA0","capacity":"4096","type":"sata"}"#;
const BLOCK: &str = r#"{"id":"12","address":"2001:db8::","cidr":48,"subnets":[{"id":"13","address":"2001:db8:0:1::","cidr":64}]}"#;

fn owned_item(id: u64, fields: &str) -> String {
    format!(r#"{{"id":"{id}","organization_id":"{ORG}","project_id":"{PROJECT}",{fields}}}"#)
}

fn server() -> String {
    owned_item(
        42,
        r#""zone":"fr-par-1","status":"ready","hostname":"example""#,
    )
}

fn virtual_item() -> String {
    format!(
        r#"{{"id":"vps-42","project_id":"{PROJECT}","organization_id":"{ORG}","status":"active","ips":["192.0.2.1"]}}"#
    )
}

fn list(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}

fn locality(access: Access) -> Locality {
    if access == Access::Phoenix {
        Locality::Zonal(Zone::FrPar1)
    } else {
        Locality::Global
    }
}

fn review<'a, O: Operation>(access: Access, request: &'a Record<'a, O>) -> DedicatedReview<'a> {
    DedicatedReview::for_request(access, project(), locality(access), request)
}

fn case<'a>(access: Access, evidence: &'a DedicatedReview<'a>) -> Case<'a> {
    let intent = Intent::default().dedicated(evidence).sensitive();
    Case {
        account: project(),
        locality: locality(access),
        intent: if access == Access::Phoenix {
            intent
        } else {
            intent.experimental()
        },
    }
}

// Build the independently reviewed and dispatched records separately. Expected
// paths and responses below never come from the operation renderer.
macro_rules! read {
    ($family:ident,$request:expr,$path:expr,$body:expr $(,)?) => {{
        let approved = $request;
        let evidence = review(Access::$family, &approved);
        case(Access::$family, &evidence).exchange($request, Method::Get, $path, None, $body)
    }};
}

mod failures;
mod inventory;
mod linked;
mod rpn_reads;
