use super::*;
use crate::{
    credentials::{BearerToken, CredentialSnapshot, Credentials},
    endpoint::{Destination, GenerativePath},
    identity::ProjectId,
    progress::{GateDecision, RateGate, RateHeaders, ScheduleLimits},
    workflow::{Approval, Confirmation, Delivery, RemoteState, Risk, WorkflowScope},
};
use cloud_sdk::{
    Method,
    authentication::{CredentialAttemptStatus, CredentialTimestamp},
    operation::{
        CurrencyCode, PermitClock, PermitContext, PermitTimestamp, PermitValidity, PlanCost,
    },
    retry::{DigestAlgorithm, FingerprintHasher, MonotonicDuration, MonotonicInstant},
    transport::*,
};
use core::{
    fmt,
    future::Future,
    task::{Context, Poll, Waker},
};

mod batch;
mod events;
mod policy;
mod schemas;
mod wire;
use wire::Wire;

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const LIMITS: Limits = Limits {
    request: 8192,
    response: 4096,
    output_tokens: 512,
};
const LANGUAGE: LanguageModel<'static> = LanguageModel {
    id: "gpt-oss-120b",
    max_output: 256,
    vision: true,
    audio: true,
    functions: true,
    structured: true,
    reasoning: true,
};
const MESSAGES: [Message<'static>; 1] = [Message::User(Content::Text("private-prompt"))];
const MODEL_LIST:&[u8]=br#"{"object":"list","data":[{"id":"fixture","object":"model","created":3,"owned_by":"private-owner"}]}"#;
const CHAT_REPLY:&[u8]=br#"{"id":"a","object":"chat.completion","model":"gpt-oss-120b","created":1,"choices":[{"index":0,"message":{"role":"assistant","content":"private-result","reasoning_content":"private-thought"},"logprobs":null,"finish_reason":"stop"}],"usage":{"total_tokens":8,"completion_tokens":3,"prompt_tokens":5}}"#;

fn ok<T, E: fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("fixture: {e:?}"))
}
fn ready<F: Future>(f: F) -> F::Output {
    let mut f = core::pin::pin!(f);
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!(),
    }
}
fn send<F: Future + Send>(f: F) -> F::Output {
    ready(f)
}
fn project() -> ProjectId<'static> {
    ok(ProjectId::new(PROJECT))
}
fn destination() -> Destination<'static> {
    ok(Destination::generative(
        project(),
        GenerativePath::DefaultProject,
    ))
}
fn chat() -> Chat<'static> {
    Chat {
        model: LANGUAGE,
        messages: &MESSAGES,
        options: ChatOptions::default(),
    }
}
fn responses() -> ResponseRequest<'static> {
    ResponseRequest {
        model: LANGUAGE,
        input: Input::Text("private-prompt"),
        options: ResponseOptions::default(),
    }
}
fn embedding() -> EmbeddingRequest<'static> {
    EmbeddingRequest {
        model: "vector",
        full_dimensions: 2,
        matryoshka: false,
        dimensions: None,
        input: EmbeddingInput::Text("private-prompt"),
        encoding_format: None,
    }
}
fn rerank() -> RerankRequest<'static> {
    RerankRequest {
        model: "rank",
        query: "private-prompt",
        documents: &["one", "two"],
        top_n: Some(1),
    }
}

fn at() -> PermitTimestamp {
    PermitTimestamp::from_seconds(10)
}
struct Time;
impl PermitClock for Time {
    fn now(&self) -> PermitTimestamp {
        at()
    }
}
impl Clock for Time {
    fn monotonic(&self) -> MonotonicInstant {
        MonotonicInstant::new(10_000)
    }
}

// Opaque test double. No digest is used for security or replay in fixtures.
struct FixtureDigest;
impl FingerprintHasher for FixtureDigest {
    type Error = ();
    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }
    fn digest(&self, bytes: &[u8], output: &mut [u8]) -> Result<usize, ()> {
        assert!(!bytes.is_empty());
        output.fill(0x5a);
        Ok(32)
    }
}

fn confirm(dst: Destination<'_>, approval: Approval) -> Confirmation<'_> {
    Confirmation::new(
        ok(WorkflowScope::from_destination(dst)),
        ok(PermitContext::new(b"fixture-review")),
        ok(PermitValidity::new(at(), PermitTimestamp::from_seconds(20))),
        approval,
        RemoteState::Satisfied,
    )
}
fn cost() -> Approval {
    Approval::BillableMutation(price())
}
fn price() -> PlanCost {
    ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 125, 150))
}

fn gate() -> RateGate<'static> {
    let d = MonotonicDuration::new;
    RateGate::new(
        ok(rate_scope(project())),
        ok(ScheduleLimits::new(64, d(10_000), d(60_000), d(90_000))),
        Time.monotonic(),
    )
}
fn owner<'a>(dst: Destination<'a>, scratch: &'a mut [u8]) -> Credentials<'a, BearerToken> {
    let scope = ok(ok(dst.authentication(scratch)).credential_scope());
    let mut bytes = *b"local-fixture";
    let token = ok(BearerToken::from_mut_bytes(&mut bytes));
    ok(Credentials::new(
        scope,
        token,
        None,
        CredentialTimestamp::from_seconds(10),
    ))
}
fn snapshot<'a>(
    owner: &Credentials<'a, BearerToken>,
    dst: Destination<'_>,
) -> CredentialSnapshot<'a, BearerToken> {
    let mut scratch = [0; 512];
    let scope = ok(ok(dst.authentication(&mut scratch)).credential_scope());
    ok(owner.snapshot(scope, CredentialTimestamp::from_seconds(10)))
}

fn execute(
    call: Call<'_, '_>,
    client: &Wire<'_>,
    held: &CredentialSnapshot<'_, BearerToken>,
    gate: &mut RateGate<'_>,
    mode: u8,
) -> Result<Reply, Failure> {
    let mut body = [0xa5; 4096];
    let mut headers = [0xa5; 1024];
    let buffers = Buffers::new(&mut body, &mut headers);
    let result = match mode {
        0 => call.execute_blocking(client, held, &Time, gate, buffers),
        1 => send(call.execute_async(client, held, &Time, gate, buffers)),
        _ => ready(call.execute_local(client, held, &Time, gate, buffers)),
    };
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    result
}

fn checked_billable(
    req: Request<'_>,
    client: &Wire<'_>,
    rate: &mut RateGate<'_>,
    mode: u8,
) -> Result<Reply, Failure> {
    let mut assignment = [0; 512];
    let held = snapshot(&owner(destination(), &mut assignment), destination());
    let mut work = Workspace::default();
    let mut body = [0; 8192];
    let prepared = ok(req.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut body,
    ));
    let mut digest = [0; 32];
    let mut plan = ok(prepared.confirm(
        confirm(destination(), cost()),
        &mut [0; 16384],
        &mut digest,
        &FixtureDigest,
    ));
    let mut permit = ok(plan.authorize(at()));
    let result = execute(ok(permit.begin(at())), client, &held, rate, mode);
    assert_eq!(permit.delivery(), Delivery::Checked);
    assert!(permit.begin(at()).is_err());
    result
}

fn exercise(req: Request<'_>, client: &Wire<'_>, risk: Risk, check: impl Fn(Reply)) {
    let mut assignment = [0; 512];
    let credentials = owner(destination(), &mut assignment);
    let held = snapshot(&credentials, destination());
    let mut rate = gate();
    let mut body = [0xa5; 8192];
    let mut work = Workspace::default();
    let prepared = ok(req.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut body,
    ));
    assert_eq!(prepared.policy().risk(), risk);
    for mode in 0..3 {
        let result = if risk == Risk::Read {
            execute(ok(prepared.read()), client, &held, &mut rate, mode)
        } else {
            assert!(prepared.read().is_err());
            let mut fp = [0xa5; 16384];
            let mut digest = [0xa5; 32];
            let approval = match risk {
                Risk::BillableMutation => cost(),
                Risk::BillableDestructive => Approval::BillableDestructive(price()),
                Risk::Destructive => Approval::Destructive,
                _ => unreachable!(),
            };
            let mut plan = ok(prepared.confirm(
                confirm(destination(), approval),
                &mut fp,
                &mut digest,
                &FixtureDigest,
            ));
            let mut permit = ok(plan.authorize(at()));
            let outcome = execute(ok(permit.begin(at())), client, &held, &mut rate, mode);
            assert_eq!(permit.delivery(), Delivery::Checked);
            assert!(permit.begin(at()).is_err());
            outcome
        };
        let reply = ok(result);
        assert!(!alloc::format!("{reply:?}").contains("private-"));
        check(reply);
        let mode = match mode {
            0 => "blocking",
            1 => "send",
            2 => "local",
            _ => unreachable!("unknown mode"),
        };
        crate::witness::reviewed(prepared.policy(), mode);
    }
    assert_eq!(client.count(), 3);
    assert_eq!(rate.observations(), 3);
    assert_eq!(credentials.status().1, CredentialAttemptStatus::Open);
    drop(prepared);
    assert!(body.iter().all(|b| *b == 0));
}

#[test]
fn list_models() {
    exercise(
        Request::ListModels,
        &Wire::new(Method::Get, "/v1/models", MODEL_LIST),
        Risk::Read,
        |r| {
            let Reply::Models(m) = r else { unreachable!() };
            assert_eq!(m.data.len(), 1);
        },
    );
}
#[test]
fn create_chat_completion() {
    exercise(
        Request::Chat(&chat()),
        &Wire::new(Method::Post, "/v1/chat/completions", CHAT_REPLY),
        Risk::BillableMutation,
        |r| {
            let Reply::Chat(c) = r else { unreachable!() };
            assert_eq!(c.usage.map(|u| u.total_tokens), Some(8));
        },
    );
}
#[test]
fn create_response() {
    let body=br#"{"id":"resp","object":"response","status":"completed","model":"gpt-oss-120b","created_at":2,"output":[{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"private-out","annotations":[{}]}]}],"text":{"format":{"type":"text"}},"usage":{"input_tokens":2,"output_tokens":1,"total_tokens":3}}"#;
    exercise(
        Request::Response(&responses()),
        &Wire::new(Method::Post, "/v1/responses", body),
        Risk::BillableMutation,
        |r| {
            let Reply::Response(c) = r else {
                unreachable!()
            };
            assert_eq!(c.status, GenerationStatus::Completed);
        },
    );
}
#[test]
fn create_embedding() {
    let body=br#"{"id":42,"object":"list","created":10,"model":"vector","data":[{"index":0,"object":"embedding","embedding":[1,-2.5]}],"usage":{"prompt_tokens":2,"total_tokens":2,"completion_tokens":0}}"#;
    exercise(
        Request::Embedding(&embedding()),
        &Wire::new(Method::Post, "/v1/embeddings", body),
        Risk::BillableMutation,
        |r| {
            let Reply::Embeddings(c) = r else {
                unreachable!()
            };
            assert_eq!(
                c.data.first().and_then(|e| e.embedding.coordinate(1)),
                Some(-2.5)
            );
        },
    );
}
#[test]
fn create_rerank() {
    let body=br#"{"id":8,"model":"rank","results":[{"index":1,"relevance_score":0.8,"document":{"text":"two"}}],"usage":{"total_tokens":12}}"#;
    exercise(
        Request::Rerank(&rerank()),
        &Wire::new(Method::Post, "/v1/rerank", body),
        Risk::BillableMutation,
        |r| {
            let Reply::Rankings(c) = r else {
                unreachable!()
            };
            assert_eq!(c.results.first().map(|r| r.index), Some(1));
        },
    );
}

#[test]
fn all_json_exchanges() {
    crate::witness::verify(include_str!("tests/json.tsv"), || {
        create_chat_completion();
        create_embedding();
        create_rerank();
        create_response();
        list_models();
    });
}
