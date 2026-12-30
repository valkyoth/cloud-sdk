# Serverless Generative API

Enable `generative` on `cloud-sdk-scaleway`. This selects only `alloc`,
`multipart` and `sse`. No client, system clock or credentials are discovered.
Use the [pinned OpenAPI source](https://www.scaleway.com/en/developers/api/generative-apis/v1/schema.yml)
and [Scaleway's compatibility notes](https://www.scaleway.com/en/developers/api/generative-apis/)
rather than assuming arbitrary OpenAI parameters are supported. This API
does not manage consumption limits or deployments.

See [audio and batch operations](SCALEWAY_GENERATIVE_BATCH.md) for multipart,
Object Storage references, cancellation and paginated reads. See
[event streams](SCALEWAY_GENERATIVE_STREAMS.md) for incremental chat,
Responses and transcription.

## Setup

Prepare the expected serverless destination and credential scope independently
of response data. Enable `blocking-rustls` for `blocking_adapter` or
`async-rustls` for `async_adapter`. Both build a reusable client for the
official `https://api.scaleway.ai` origin. No arbitrary URL, automatic
replay, credential fallback or redirect. A custom executor is trusted
with the credential at dispatch.

The following is a single discovery call. For repeated calls keep the same
owner, client and rate gate. The approved token lifetime, schedule limits and
clock are inputs; the example does not discover them from the environment.

```rust
use cloud_sdk_scaleway::{
    credentials::{BearerToken, Credentials},
    endpoint::{Destination, GenerativePath},
    generative::{blocking_adapter, Buffers, Clock, Limits, Reply, Request,
        RequestTimeouts, Workspace, rate_scope},
    identity::ProjectId,
    progress::{RateGate, ScheduleLimits},
};
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};
use core::time::Duration;

# fn models(project: ProjectId<'_>, input: &mut [u8], lifetime: Option<CredentialLifetime>,
#     now: CredentialTimestamp, schedule_limits: ScheduleLimits, clock: &impl Clock)
#     -> Result<Reply, Box<dyn core::error::Error>> {
let mode = GenerativePath::DefaultProject;
let timeouts = RequestTimeouts::new(Duration::from_secs(30), Duration::from_secs(5))?;
let client = blocking_adapter(project, mode, timeouts)?;
let destination = Destination::generative(project, mode)?;

let mut assignment = [0; 512];
let scope = destination.authentication(&mut assignment)?.credential_scope()?;
let token = BearerToken::from_mut_bytes(input)?;
let owner = Credentials::new(scope, token, lifetime, now)?;
let snapshot = owner.snapshot(scope, now)?;
let mut gate = RateGate::new(rate_scope(project)?, schedule_limits, clock.monotonic());
let mut work = Workspace::default();
let limits = Limits { request: 8192, response: 65536, output_tokens: 512 };
let prepared = Request::ListModels.prepare(
    project, mode, limits, &mut work, &mut [],
)?;
let models = prepared.read()?.execute_blocking(
    &client, &snapshot, clock, &mut gate, Buffers::new(&mut vec![0; 65536], &mut [0; 8192]),
)?;
# Ok(models)
# }
```

`GenerativePath::Project` adds `/{project_id}` before `/v1`. Explicit and default
modes are different credential audiences, even at the same origin. Model
discovery supports only `/v1/models`. A default-project caller must independently
know which project the credential selects. Use the same gate for this service
and project across attempts. Implement `PermitClock` for fresh Unix seconds and
`Clock::monotonic` for elapsed milliseconds on the C7 clock's origin.

## Priced requests

Only continue when the independent review callback accepts the **exact**
request and returns a cost, a ceiling and a short validity period. The
explicit-project credential must have been bound with `GenerativePath::Project`.
Store the delivery phase before interpreting an error as a possible retry.

```rust
use cloud_sdk::{
    operation::{PermitContext, PermitValidity, PlanCost},
    retry::FingerprintHasher,
    transport::TransportRequest,
};
use cloud_sdk_scaleway::{
    credentials::{BearerToken, CredentialSnapshot},
    endpoint::{Destination, GenerativePath},
    generative::{async_adapter, Buffers, Chat, Clock, Content, LanguageModel,
        Limits, Message, Reply, Request, RequestTimeouts, Workspace},
    identity::ProjectId,
    progress::RateGate,
    workflow::{Approval, Confirmation, Delivery, RemoteState, WorkflowScope},
};

# type Reason = Box<dyn core::error::Error>;
# async fn ask(
#     project: ProjectId<'_>, reviewed_profile: LanguageModel<'_>, prompt: &str,
#     project_snapshot: &CredentialSnapshot<'_, BearerToken>, timeouts: RequestTimeouts,
#     clock: &(impl Clock + Sync), gate: &mut RateGate<'_>, review_id: &[u8],
#     inspect_exact_request: impl FnOnce(TransportRequest<'_>) -> Result<(PlanCost, PermitValidity), Reason>,
#     hasher: &impl FingerprintHasher, canonical_scratch: &mut [u8], digest_storage: &mut [u8],
#     record: impl FnOnce(Delivery),
# ) -> Result<Reply, Reason> {
let client = async_adapter(project, GenerativePath::Project, timeouts)?;
let configured_project_destination = Destination::generative(project, GenerativePath::Project)?;
let mut work = Workspace::default();
let limits = Limits { request: 8192, response: 65536, output_tokens: 512 };
let mut body = [0; 8192];
let messages = [Message::User(Content::Text(prompt))];
let chat = Chat { model: reviewed_profile, messages: &messages, options: Default::default() };
let prepared = Request::Chat(&chat).prepare(
    project, GenerativePath::Project, limits, &mut work, &mut body,
)?;
let (reviewed_price, validity) = prepared.review(inspect_exact_request)??;
let decision = Confirmation::new(
    WorkflowScope::from_destination(configured_project_destination)?,
    PermitContext::new(review_id)?, validity,
    Approval::BillableMutation(reviewed_price), RemoteState::Unchecked,
);
let mut plan = prepared.confirm(decision, canonical_scratch, digest_storage, hasher)?;
let mut permit = plan.authorize(clock.now())?;
let call = permit.begin(clock.now())?;
let result = call.execute_async(
    &client, project_snapshot, clock, gate, Buffers::new(&mut vec![0; 65536], &mut [0; 8192]),
).await;
record(permit.delivery());
# Ok(result?)
# }
```

The example inputs are caller-owned, not defaults. Use an admitted strong
`FingerprintHasher`, e.g. SHA-256, with its exact output width and canonical
scratch sized for the complete sensitive body plus context. Never substitute
the fixture digest. Keep the permit until delivery has been reconciled.
`execute_local` also accepts local-only clients and clocks. The three
methods consume the call. A dropped future consumes the C13 reservation
even before polling. Authentication rejection closes the generation;
unknown delivery also closes it. A completed HTTP exchange does not imply
successful decoding or authorize another billable attempt.

C12 gates every call and observes retained request/token quota triplets and
Retry-After on both successes and admitted errors. Malformed quota metadata
or an exceeded schedule budget stops the gate without discarding a checked
reply. Keep the result, especially a new batch ID. Separately call
`gate.check(prepared.rate_scope(), clock.monotonic())` to see the stored
error or current cooldown. A stopped gate blocks the next dispatch.
Status and delivery phase are available on `Failure`. No gate decision
authorizes replay.

## JSON operations

| Request | Method and suffix | Successful result | Approval |
| --- | --- | --- | --- |
| `ListModels` | GET /v1/models | `Models` | Read |
| `Response` | POST /v1/responses | `Response` | BillableMutation |
| `Chat` | POST /v1/chat/completions | `Chat` | BillableMutation |
| `Embedding` | POST /v1/embeddings | `Embeddings` | BillableMutation |
| `Rerank` | POST /v1/rerank | `Rankings` | BillableMutation |

- Select capabilities and dimensions from an independently reviewed
  [model catalog](https://www.scaleway.com/en/docs/generative-apis/reference-content/supported-models/).
  Discovery results do not confer capabilities. The pinned Responses
  profile admits only gpt-oss-120b. Check input token limits independently
  with the chosen tokenizer. Output budgets include the number of choices;
  omitted maxima use the reviewed model ceiling. A local cost confirmation
  is not a guarantee of server pricing.
- `Field` distinguishes omitted, null and non-null values. Unsupported
  upstream fields have no generic insertion path. Contradictions in the
  source resolve conservatively: Responses rejects instructions, top log
  probabilities, storage and non-disabled truncation. The invisible suffix
  in two schema property aliases is not a wire key; both spell `content`.
  Only declared function tools are selectable. Strict function validation and
  parallel-call settings may be ignored remotely. Validate output before use.
- Schema fragments accept only bounded JSON objects. Prior function
  arguments are JSON strings containing such objects. For chat choices with
  `FinishReason::Length`, the SDK checks tool names but preserves argument
  strings as **unvalidated, potentially truncated text**. Do not execute
  these calls. The SDK never invokes functions, executes code or retrieves
  media. HTTPS references and data images go to the model as supplied;
  obtain permission to disclose them.
- Embeddings support scalar or multiple input strings (2048 maximum),
  JSON numbers or standard Base64 little-endian float32 vectors. Checked
  dimensions are bounded by C11 (8192 coordinates); reduced dimensions
  require the reviewed model capability. For default or explicit float output,
  preparation requires `(dimensions + 4) * input_count + 16 <= 32768` to
  fit the JSON value budget. Base64 uses one string per vector. Both formats
  still need a sufficient response byte budget. Rerank accepts at most 1000 strings.
  Invalid or duplicate indices, model substitutions, non-finite numbers and
  inconsistent usage totals fail closed.
- The [C11 JSON decoder](SCALEWAY_WIRE.md) limits structure and text in
  addition to explicit request and response budgets. Slice storage is cleared
  on drop. Returned text, token bytes and vectors use protected storage.
  Input strings and copies made inside inspection callbacks remain the
  caller's responsibility. Do not log prompts, outputs, tool data or URLs.

## Offline evidence

Run `python3 scripts/scaleway_generative_gate.py`. The JSON report pairs
the 14 exact owner 72 through 74 contract IDs, methods, paths and SHA-256
hashes with passing, three-mode fixtures. Ledger risk fields
are intentionally not used as authorization. Run
`cargo test --locked --offline -p cloud-sdk-scaleway --features generative`
for the complete suite. No live model or Object Storage access is needed.
