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
const BLOCK: &str = r#"{"id":"12","address":"2001:db8::","cidr":48,"subnets":[{"id":"13","address":"2001:db8::","cidr":56,"subnets":[{"id":"14","address":"2001:db8:0:1::","cidr":64}]}]}"#;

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

use DedicatedChange as Change;

fn with_password(use_secret: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    let mut buffer = sample_password(16).into_bytes();
    let outcome = {
        let secret = cloud_sdk_sanitization::SecretBuffer::new(&mut buffer);
        use_secret(ok(core::str::from_utf8(secret.as_slice())))
    };
    assert!(buffer.iter().all(|byte| *byte == 0));
    outcome
}

const ORDER: Change<'static> = Change::Order {
    remaining: 2,
    outstanding: 0,
};
const DISKS: &[DedicatedDisk<'static>] = &[
    DedicatedDisk {
        server_id: 42,
        id: 81,
        connector: "SATA0",
        capacity: 4096,
    },
    DedicatedDisk {
        server_id: 42,
        id: 82,
        connector: "SATA1",
        capacity: 4096,
    },
];

fn current(status: &str) -> Result<ControlResponse<api::GetServer>> {
    Ok(read!(
        Phoenix,
        api::GetServer::request(42)?,
        &format!("{BASE}/servers/42"),
        &owned_item(
            42,
            &format!(r#""zone":"fr-par-1","has_bmc":true,"status":"{status}""#)
        ),
    ))
}

fn system(kind: &str) -> Result<ControlResponse<api::GetOS>> {
    Ok(read!(
        Phoenix,
        api::GetOS::request(3, 42)?.with(api::GetOS::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/os/3?server_id=42&project_id={PROJECT}"),
        &format!(
            r#"{{"id":3,"name":"Test","type":"{kind}","requires_user":false,"requires_admin_password":false,"requires_panel_password":false,"requires_license":false,"allow_ssh_keys":true,"allow_custom_partitioning":true,"max_partitions":4,"allowed_filesystems":["ext4","swap"]}}"#
        ),
    ))
}

fn active_vps() -> Result<ControlResponse<virtual_server::GetServer>> {
    Ok(read!(
        Vps,
        virtual_server::GetServer::request("vps-42")?,
        "/vps/v1/servers/vps-42",
        &virtual_item()
    ))
}

fn invites() -> Result<ControlResponse<v1::ListRpnInvites>> {
    Ok(read!(
        RpnV1,
        v1::ListRpnInvites::request(PROJECT)?,
        &format!("/dedibox/v1/rpnv1/invites?project_id={PROJECT}"),
        &list(
            "members",
            r#"{"id":"4","group_id":"9","status":"pending_invitation"}"#
        ),
    ))
}

macro_rules! change {
    ($family:ident,$request:expr,$approval:expr,$method:ident,$path:expr,$body:expr,$response:expr $(,)?) => {{
        let approved = $request;
        let binding = review(Access::$family, &approved);
        case(Access::$family, &binding).rejects(&approved, ContractError::Intent);
        let checked = binding.change($approval);
        let _ = case(Access::$family, &checked).exchange(
            $request,
            Method::$method,
            $path,
            $body,
            $response,
        );
    }};
}

mod delivery;
mod networks;
mod policy;
mod provisioning;
mod recovery;
mod vps_actions;
