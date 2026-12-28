//! Independently specified targets and responses. Reserved names, TEST-NET
//! addresses and synthetic placeholders only; all transport is local mock.
use super::*;
use crate::control::domain::v2beta1::{api as z, registrar as reg};
use crate::identity::ResourceId;
use alloc::{format, string::String};

mod certificates;
mod delegation;
mod delivery;
mod domains;
mod orders;
mod people;
mod records;
mod safeguards;
mod tasks;
mod zones;

const ROOT: &str = "/domain/v2beta1";
const NAME: &str = "example.test";
const SUB: &str = "dev.example.test";
const HOST: &str = "ns.example.test";
const CONTACT: &str = "33333333-3333-4333-8333-333333333333";
const TASK: &str = "44444444-4444-4444-8444-444444444444";
const VERSION: &str = "55555555-5555-4555-8555-555555555555";
const ITEM: &str = "66666666-6666-4666-8666-666666666666";
const TRANSFER: &str = "77777777-7777-4777-8777-777777777777";
const OTHER: &str = "88888888-8888-4888-8888-888888888888";
const START: &str = "2026-03-01T00:00:00Z";
const END: &str = "2026-03-02T00:00:00Z";
const HELD: &str = "fictional-value";
const RECORD: &str = r#"{"data":"192.0.2.1","name":"www","ttl":600,"type":"A"}"#;

fn cx() -> Case<'static> {
    Case {
        account: project(),
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn id(value: &str) -> ResourceId<'_> {
    ok(ResourceId::new(value))
}

fn review<'a, O: Operation>(record: &'a Record<'a, O>, change: DnsChange) -> DnsReview<'a> {
    DnsReview::new(project(), change, record)
}

fn approved<'a>(proof: &'a DnsReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().review_dns(proof),
        ..cx()
    }
}

fn priced<'a>(review: DnsReview<'a>, offers: &'a [DnsOffer<'a>]) -> DnsReview<'a> {
    ok(review.priced(offers, ok(CurrencyCode::new("EUR")), 2, 120))
}

fn zone_state() -> DnsEvidence<'static> {
    DnsEvidence::Zone {
        zone: NAME,
        scaleway_ns: true,
    }
}

fn archive() -> DnsEvidence<'static> {
    DnsEvidence::Version {
        zone: NAME,
        id: id(VERSION),
    }
}

fn registrar(change: DnsChange) -> DnsEvidence<'static> {
    DnsEvidence::Domain {
        domain: NAME,
        external: change == DnsChange::RemoveExternal,
        scaleway_ns: true,
        dnssec_supported: true,
        dnssec_enabled: change == DnsChange::DisableDnssec,
        transfer_locked: change == DnsChange::Unlock,
        auto_renew: change == DnsChange::StopRenewal,
    }
}

fn failed(status: &str) -> DnsEvidence<'_> {
    DnsEvidence::FailedTransfer {
        domain: NAME,
        task: id(TASK),
        transfer: id(TRANSFER),
        status,
    }
}

fn run<O: Operation>(
    approval: &DnsReview<'_>,
    request: Record<'_, O>,
    method: Method,
    path: &str,
    data: Option<&str>,
    reply: &str,
) -> ControlResponse<O> {
    cx().rejects(&request, ContractError::Intent);
    let response =
        approved(approval).exchange(request, method, &format!("{ROOT}/{path}"), data, reply);
    if O::ID.contains("/List") && O::ID != "domain/v2beta1/Api/ListDNSZoneNameservers" {
        assert_eq!(response.page().map(Page::count), Some(1));
        assert_eq!(response.page().and_then(Page::total), Some(1));
    }
    response
}

fn read<O: Operation>(request: Record<'_, O>, path: &str, response: &str) -> ControlResponse<O> {
    assert_eq!(O::RISK, Risk::Read);
    let decoded = cx().exchange(
        request,
        Method::Get,
        &format!("{ROOT}/{path}"),
        None,
        response,
    );
    if O::ID.contains("/List") && O::ID != "domain/v2beta1/Api/ListDNSZoneNameservers" {
        assert_eq!(decoded.page().map(Page::count), Some(1));
        assert_eq!(decoded.page().and_then(Page::total), Some(1));
    } else {
        assert!(decoded.page().is_none());
    }
    decoded
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}

fn zone(sub: &str) -> String {
    let name = if sub.is_empty() {
        String::from(NAME)
    } else {
        format!("{sub}.{NAME}")
    };
    format!(
        r#"{{"domain":"{NAME}","subdomain":"{sub}","dns_zone":"{name}","status":"active","project_id":"{PROJECT}","ns":["ns0.dom.scw.cloud","ns1.dom.scw.cloud"],"srn":"srn://domain.scw.eu/dns-zones/{name}"}}"#
    )
}

fn contact() -> String {
    format!(
        r#"{{"id":"{CONTACT}","project_id":"{PROJECT}","organization_id":"{ORG}","legal_form":"individual","firstname":"Example","lastname":"Holder","email":"owner@example.test","phone_number":"+33.123456789","country":"FR","whois_opt_in":false,"resale":false,"status":"active","email_status":"validated"}}"#
    )
}

fn domain() -> String {
    format!(
        r#"{{"domain":"{NAME}","project_id":"{PROJECT}","organization_id":"{ORG}","status":"active","registrar":"SCALEWAY","is_external":false,"auto_renew_status":"disabled","pending_trade":false,"epp_code":[]}}"#
    )
}

fn host() -> String {
    format!(r#"{{"domain":"{NAME}","name":"{HOST}","ips":["192.0.2.1"],"status":"active"}}"#)
}

fn order() -> String {
    format!(
        r#"{{"domains":["{NAME}"],"project_id":"{PROJECT}","organization_id":"{ORG}","task_id":"{TASK}","created_at":"{START}"}}"#
    )
}

fn task(status: &str) -> String {
    format!(
        r#"{{"id":"{TASK}","project_id":"{PROJECT}","organization_id":"{ORG}","domain":"{NAME}","type":"renew_domain","status":"{status}","started_at":"{START}","updated_at":"{END}"}}"#
    )
}

fn tld() -> &'static str {
    r#"{"name":"test","duration_in_years_min":1,"duration_in_years_max":10,"dnssec_support":true,"idn_support":true,"offers":{"renew":{"action":"renew","operation_path":"/network/domain/domains/test/renew","price":{"currency_code":"EUR","units":"1","nanos":0}}},"specifications":{"grace_period":"1"}}"#
}
