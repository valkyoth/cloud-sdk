//! Independent, inert transport fixtures. Nothing here contacts a provider.
use super::*;
use crate::control::qaas::v1alpha1::api as q;
use crate::identity::ResourceId;
use crate::wire::scalar::{Duration, Timestamp};
use alloc::{format, string::String};

mod catalog;
mod delivery;
mod jobs;
mod limits;
mod malformed;
mod observation;
mod processes;
mod safeguards;
mod sessions;

const ROOT: &str = "/qaas/v1alpha1";
const PLATFORM: &str = "33333333-3333-4333-8333-333333333333";
const APP: &str = "44444444-4444-4444-8444-444444444444";
const SESSION: &str = "55555555-5555-4555-8555-555555555555";
const JOB: &str = "66666666-6666-4666-8666-666666666666";
const PROCESS: &str = "77777777-7777-4777-8777-777777777777";
const BOOKING: &str = "88888888-8888-4888-8888-888888888888";
const MODEL: &str = "99999999-9999-4999-8999-999999999999";
const OTHER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const START: &str = "2026-03-01T10:00:00Z";
const END: &str = "2026-03-01T10:01:00Z";
const OPAQUE: &str = "opaque-fixture";
const SETTINGS: &str = r#"{"fixture":true}"#;

const COUNTS: QaasDimensions = QaasDimensions {
    qubits: 1,
    shots: 1,
    circuits: 1,
};
const LIMITS: QaasDimensions = QaasDimensions {
    qubits: 2,
    shots: 3,
    circuits: 4,
};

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

fn dur(value: &str) -> Duration {
    ok(Duration::parse(value))
}

fn at(value: &str) -> Timestamp {
    ok(Timestamp::parse(value))
}

fn price() -> PlanCost {
    ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 100, 120))
}

fn review<'a, O: Operation>(request: &'a Record<'a, O>, change: QaasChange) -> QaasReview<'a> {
    QaasReview::new(project(), change, request)
}

fn approved<'a>(proof: &'a QaasReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().review_qaas(proof),
        ..cx()
    }
}

fn session_ev() -> QaasEvidence<'static> {
    QaasEvidence::Session {
        id: id(SESSION),
        platform: id(PLATFORM),
    }
}

fn job_ev() -> QaasEvidence<'static> {
    QaasEvidence::Job {
        id: id(JOB),
        session: id(SESSION),
    }
}

fn process_ev() -> QaasEvidence<'static> {
    QaasEvidence::Process {
        id: id(PROCESS),
        application: id(APP),
        platform: id(PLATFORM),
    }
}

fn booking() -> QaasBooking<'static> {
    QaasBooking {
        platform: id(PLATFORM),
        earliest: at(START),
        latest: at(END),
        minimum: dur("20s"),
        maximum: dur("60s"),
        remaining_day: 1,
        remaining_week: 3,
    }
}

fn job_review<'a>(request: &'a Record<'a, q::CreateJob>) -> QaasReview<'a> {
    review(request, QaasChange::CreateJob)
        .evidence(session_ev())
        .state("running")
        .capacity(id(PLATFORM), COUNTS, LIMITS)
        .duration_limit(dur("15s"))
        .priced(price())
}

fn check_page<O: Operation>(response: ControlResponse<O>) -> ControlResponse<O> {
    if O::ID.contains("/List") {
        assert_eq!(response.page().map(Page::count), Some(1));
        assert_eq!(response.page().and_then(Page::total), Some(1));
    } else {
        assert!(response.page().is_none());
    }
    response
}

fn run<O: Operation>(
    proof: &QaasReview<'_>,
    request: Record<'_, O>,
    method: Method,
    path: &str,
    data: Option<&str>,
    reply: &str,
) -> ControlResponse<O> {
    cx().rejects(&request, ContractError::Intent);
    check_page(approved(proof).exchange(request, method, &format!("{ROOT}/{path}"), data, reply))
}

fn read<O: Operation>(request: Record<'_, O>, path: &str, reply: &str) -> ControlResponse<O> {
    assert_eq!(O::RISK, Risk::Read);
    let case = if path.starts_with("applications") || path.starts_with("platforms") {
        Case::default()
    } else {
        Case {
            intent: Intent::default(),
            ..cx()
        }
        .rejects(&request, ContractError::Intent);
        cx()
    };
    check_page(case.exchange(request, Method::Get, &format!("{ROOT}/{path}"), None, reply))
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}

fn job(status: &str) -> String {
    format!(
        r#"{{"id":"{JOB}","name":"demo","session_id":"{SESSION}","status":"{status}","tags":["one","two words"]}}"#
    )
}

fn session(status: &str) -> String {
    format!(
        r#"{{"id":"{SESSION}","name":"demo","project_id":"{PROJECT}","platform_id":"{PLATFORM}","status":"{status}","max_duration":"30s","max_idle_duration":"10s","tags":["one"]}}"#
    )
}

fn process(status: &str) -> String {
    format!(
        r#"{{"id":"{PROCESS}","name":"demo","project_id":"{PROJECT}","application_id":"{APP}","platform_id":"{PLATFORM}","status":"{status}","attached_session_ids":["{SESSION}"],"tags":["one"]}}"#
    )
}

fn slot(status: &str) -> String {
    format!(
        r#"{{"id":"{BOOKING}","status":"{status}","started_at":"{START}","finished_at":"{END}","time_zone":"Europe/Paris","description":"demo"}}"#
    )
}

fn plus(item: &str, fields: &str) -> String {
    let prefix = item
        .strip_suffix('}')
        .unwrap_or_else(|| unreachable!("object fixture"));
    format!("{prefix},{fields}}}")
}
