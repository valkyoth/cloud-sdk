//! Offline API fixtures. All IDs, addresses, bodies and handoffs are synthetic.
use super::super::rdb::v1::api::*;
use super::*;
use crate::identity::{Region, ResourceId};
use crate::wire::scalar::Timestamp;
use alloc::{format, string::String};

mod access;
mod delivery;
mod diagnostics;
mod invalid;
mod lifecycle;
mod network;
mod readiness;
mod reads;
mod recovery;
mod safeguards;

const BASE: &str = "/rdb/v1/regions/fr-par";
const DB: &str = "33333333-3333-4333-8333-333333333333";
const REPLICA: &str = "44444444-4444-4444-8444-444444444444";
const ENDPOINT: &str = "55555555-5555-4555-8555-555555555555";
const BACKUP: &str = "66666666-6666-4666-8666-666666666666";
const SNAPSHOT: &str = "77777777-7777-4777-8777-777777777777";
const LOG: &str = "88888888-8888-4888-8888-888888888888";
const KEY: &str = "99999999-9999-4999-8999-999999999999";
const NETWORK: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const VERSION: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const START: &str = "2026-01-01T00:00:00Z";
const END: &str = "2026-01-02T00:00:00Z";
const EXPIRES: &str = "2026-02-01T00:00:00Z";
const OBJECT: &str = "/archive/export.bin?part=1&version=2";
const DOWNLOAD: &str = "https://s3.fr-par.scw.cloud/archive/export.bin?part=1&version=2";

fn regional() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn id(text: &str) -> ResourceId<'_> {
    ok(ResourceId::new(text))
}

const OTHER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const OTHER_ENDPOINT: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const SAMPLE: &str = "Example.9";

fn time(text: &str) -> Timestamp {
    ok(Timestamp::parse(text))
}

fn review<'a, O: Operation>(request: &'a Record<'a, O>, change: RdbChange) -> RdbReview<'a> {
    RdbReview::new(project(), Region::FrPar, change, request)
}

fn approved<'a>(evidence: &'a RdbReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().review_rdb(evidence),
        ..regional()
    }
}

fn write<O: Operation>(
    evidence: &RdbReview<'_>,
    request: Record<'_, O>,
    method: Method,
    path: &str,
    data: Option<&str>,
    response: &str,
) {
    assert_ne!(O::RISK, Risk::Read);
    regional().rejects(&request, ContractError::Intent);
    let response =
        approved(evidence).exchange(request, method, &format!("{BASE}/{path}"), data, response);
    assert!(response.page().is_none());
}

fn alice(admin: bool, other_admin: bool) -> RdbEvidence<'static> {
    RdbEvidence::User {
        instance: id(DB),
        name: "alice",
        admin,
        other_admin,
    }
}

fn replica_state() -> RdbEvidence<'static> {
    RdbEvidence::Replica {
        replica: id(REPLICA),
        primary: id(DB),
        public: Some(id(ENDPOINT)),
        private: None,
    }
}

fn origin() -> RdbEvidence<'static> {
    RdbEvidence::Backup(id(BACKUP), id(DB), "shop")
}

fn restore() -> RdbEvidence<'static> {
    RdbEvidence::Restore {
        backup: id(BACKUP),
        source: id(DB),
        database: "shop",
        destination: id(OTHER),
        target: "staging",
    }
}

fn instance() -> String {
    format!(
        r#"{{"id":"{DB}","organization_id":"{ORG}","project_id":"{PROJECT}","name":"orders","engine":"PostgreSQL-15","node_type":"db-pro2-xxs","status":"ready","region":"fr-par","volume":{{"type":"sbs_5k","size":"30000000000"}},"encryption":{{"enabled":true,"kms_key_id":"{KEY}"}},"tags":["live"],"settings":[{{"name":"future_setting","value":"on"}}],"backup_schedule":{{"frequency":24,"retention":7,"disabled":false}}}}"#
    )
}

fn endpoint() -> String {
    format!(
        r#"{{"id":"{ENDPOINT}","ip":"10.1.0.2","port":5432,"private_network":{{"private_network_id":"{NETWORK}","service_ip":"10.1.0.2/24","zone":"fr-par-1","provisioning_mode":"static"}}}}"#
    )
}

fn replica() -> String {
    format!(
        r#"{{"id":"{REPLICA}","instance_id":"{DB}","status":"ready","region":"fr-par","endpoints":[{{"id":"{ENDPOINT}","port":5432,"hostname":"replica.example.test","direct_access":{{}}}}]}}"#
    )
}

fn backup() -> String {
    format!(
        r#"{{"id":"{BACKUP}","instance_id":"{DB}","database_name":"shop","name":"nightly","status":"ready","region":"fr-par","size":"18446744073709551615","created_at":"{START}","expires_at":"{EXPIRES}","download_url":"{DOWNLOAD}","download_url_expires_at":"{END}"}}"#
    )
}

fn snapshot() -> String {
    format!(
        r#"{{"id":"{SNAPSHOT}","instance_id":"{DB}","name":"nightly","status":"ready","region":"fr-par","size":null,"created_at":"{START}","expires_at":"{EXPIRES}"}}"#
    )
}

fn log() -> String {
    format!(
        r#"{{"id":"{LOG}","node_name":"db-node-1","status":"ready","region":"fr-par","created_at":"{START}","expires_at":"{END}","download_url":"{DOWNLOAD}"}}"#
    )
}

fn database() -> &'static str {
    r#"{"name":"shop","owner":"alice","managed":false,"size":"9007199254740993"}"#
}

fn user() -> &'static str {
    r#"{"name":"alice","is_admin":false}"#
}

fn privilege() -> &'static str {
    r#"{"database_name":"shop","user_name":"alice","permission":"readonly"}"#
}

fn rule() -> &'static str {
    r#"{"ip":"192.0.2.0/24","description":"office","protocol":"tcp","action":"allow","direction":"inbound","port":5432}"#
}

fn page(field: &str, item: &str) -> String {
    format!(r#"{{"{field}":[{item}],"total_count":1}}"#)
}

fn get<O: Operation>(request: Record<'_, O>, path: &str, body: &str) -> ControlResponse<O> {
    assert_eq!(O::RISK, Risk::Read);
    let response = regional().exchange(request, Method::Get, &format!("{BASE}/{path}"), None, body);
    if O::ID.contains("/List") && !O::ID.contains("/ListInstanceLogs") {
        assert_eq!(response.page().map(Page::count), Some(1));
        assert_eq!(response.page().and_then(Page::total), Some(1));
    } else {
        assert!(response.page().is_none());
    }
    response
}
