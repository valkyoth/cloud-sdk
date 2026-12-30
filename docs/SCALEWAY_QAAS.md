# QaaS control contracts (C70)

The `control` feature exposes `cloud_sdk_scaleway::control::qaas::v1alpha1::api`.
All 32 operations are global, with the fixed prefix `/qaas/v1alpha1` at
`api.scaleway.com`. The provider describes this **public alpha** service as
experimental with no contractual SLA. These are documented API rows, not
SDK-only experimental admissions. The SDK does not select or run workloads,
interpret their contents, follow result links, or authenticate to another service.

## Evidence

- [Public v1alpha1 schema](https://www.scaleway.com/en/developers/api/qaas/v1alpha1/schema.yml):
  inventory observed 2026-12-30 13:51:32 UTC, documentation build `v1.9523.0`,
  91,972 bytes, SHA-256
  `262b2a821df8aaaf2c8848d68b756fb432baf2760b843741c4372e6e8a68a966`.
  Use the locked copy for reproducibility. `info.description` covers locality and
  SLA. Each resource's `srn.pattern` uses `quantum`, **not** `qaas`, followed
  by the resource collection and ID. This client checks the global locality,
  collection and exact ID, never treating an SRN as a URL.
- [Generated Go API at 5b23725a](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/qaas/v1alpha1/qaas_sdk.go):
  `CreateJobRequest`, `CreateSessionRequest`, `UpdateSessionRequest` and
  `Job.JobDuration` use `*scw.Duration`. The schema fields and
  [Python marshalling at 39bcd444](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-async/scaleway_async/qaas/v1alpha1/marshalling.py)
  use string values. Send normalized seconds strings such as `"30s"` or
  `"2.5s"`, not the older object example in the schema introduction.
- [Async Python API](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-async/scaleway_async/qaas/v1alpha1/api.py):
  `create_process` requires `name`, already included by the shared requiredness
  supplement. [C70 decisions](../scripts/scaleway_catalog/qaas.py) additionally
  require `max_duration` for job and session creation, and `project_id` and
  `payload` for model creation. These are local safety requirements, not
  assertions about undocumented server defaults. SDKs are offline evidence only.

## Operation matrix

`Sensitive` means `Intent::sensitive()` is required even if the successful
response normally contains only metadata. `Review` names a `QaasChange`;
`None` requires no product-specific approval. All non-GET operations require
independent, satisfied remote preconditions and a fresh workflow permit.
DELETE returns an empty 204. Other operations return JSON 200. GET and
DELETE have no request body. Cancel and terminate POST an empty JSON object.
The remaining POST and PATCH operations send typed JSON.

| Operation | Relative target | Workflow | Sensitive | Review |
| --- | --- | --- | --- | --- |
| `CancelJob` | `POST /jobs/{job_id}/cancel` | Destructive | Yes | CancelJob |
| `CancelProcess` | `POST /processes/{process_id}/cancel` | Destructive | Yes | CancelProcess |
| `CreateJob` | `POST /jobs` | BillableMutation | Yes | CreateJob |
| `CreateModel` | `POST /models` | BillableMutation | Yes | CreateModel |
| `CreateProcess` | `POST /processes` | BillableMutation | Yes | CreateProcess |
| `CreateSession` | `POST /sessions` | BillableMutation | Yes | CreateSession |
| `DeleteJob` | `DELETE /jobs/{job_id}` | Destructive | No | DeleteJob |
| `DeleteProcess` | `DELETE /processes/{process_id}` | Destructive | No | DeleteProcess |
| `DeleteSession` | `DELETE /sessions/{session_id}` | Destructive | No | DeleteSession |
| `GetApplication` | `GET /applications/{application_id}` | Read | No | None |
| `GetBooking` | `GET /bookings/{booking_id}` | Read | Yes | Inspect |
| `GetJob` | `GET /jobs/{job_id}` | Read | Yes | Inspect |
| `GetJobCircuit` | `GET /jobs/{job_id}/circuit` | Read | Yes | Inspect |
| `GetModel` | `GET /models/{model_id}` | Read | Yes | None |
| `GetPlatform` | `GET /platforms/{platform_id}` | Read | No | None |
| `GetProcess` | `GET /processes/{process_id}` | Read | Yes | None |
| `GetSession` | `GET /sessions/{session_id}` | Read | Yes | None |
| `ListApplications` | `GET /applications` | Read | No | None |
| `ListBookings` | `GET /bookings` | Read | Yes | Inspect |
| `ListJobResults` | `GET /jobs/{job_id}/results` | Read | Yes | Inspect |
| `ListJobs` | `GET /jobs` | Read | Yes | Inspect |
| `ListModels` | `GET /models` | Read | Yes | None |
| `ListPlatforms` | `GET /platforms` | Read | No | None |
| `ListProcessResults` | `GET /processes/{process_id}/results` | Read | Yes | Inspect |
| `ListProcesses` | `GET /processes` | Read | Yes | None |
| `ListSessionACLs` | `GET /sessions/{session_id}/acls` | Read | Yes | Inspect |
| `ListSessions` | `GET /sessions` | Read | Yes | None |
| `TerminateSession` | `POST /sessions/{session_id}/terminate` | Destructive | Yes | TerminateSession |
| `UpdateBooking` | `PATCH /bookings/{booking_id}` | Mutation | Yes | UpdateBooking |
| `UpdateJob` | `PATCH /jobs/{job_id}` | Mutation | Yes | UpdateJob |
| `UpdateProcess` | `PATCH /processes/{process_id}` | Mutation | Yes | UpdateProcess |
| `UpdateSession` | `PATCH /sessions/{session_id}` | BillableDestructive | Yes | UpdateSession |

Every `List*` uses 1-based `page`, `page_size` (1 through 100), and
`total_count` in the body. Preserve filters, account and sort order for a
traversal. Repeated `tags` are separate escaped query pairs. The SDK checks
the collection name, page count, total and applicable filters; do not treat a
result list as evidence that the parent completed. `ListJobs` requires exactly
one of `session_id` and `project_id`. Although the schema permits listing
bookings by platform, this client always requires the `project_id` filter
because booking rows omit ownership. An optional `platform_id` narrows it.

## Review and scope

Use the caller's trusted account, project and independently selected resource
IDs. The two catalog families allow reads without a project. Everything else
requires a project, including calls whose wire shape does not carry one.
Resource IDs use the SDK's canonical UUID type. Responses with project or
organization fields must agree with the selected scope. Models, sessions and
processes must identify their project. For a job, check the owning session;
for a process check its application and platform; for a session check its
platform. Some replies (notably circuits, ACLs, bookings and results) omit
scope or parent IDs. Verify ownership separately **before** dispatch.
An ACL list, platform filter or absent project field does not prove access.

Build `QaasReview::new(account, change, &reviewed_request)` from the exact
reviewed input. Bind it using `Intent::review_qaas(&review)`. Another product
approval replaces it. Every assigned field is checked, including repeated
filter order, nested fields and explicit options. Use the same borrowed
storage for opaque strings; even a distinct copy with the same bytes does
not substitute for the reviewed slice. Keep data immutable until completion.
Never log inputs, results, model links, request targets or progress messages.

This inert example constructs only local objects; IDs, dimensions, limits,
duration and price are synthetic. In an application obtain all evidence
independently, immediately before review.

```rust
use cloud_sdk::operation::CurrencyCode;
use cloud_sdk_scaleway::{
    control::{
        execute::PlanCost, qaas::v1alpha1::api as q, Intent, QaasChange,
        QaasDimensions, QaasEvidence, QaasReview,
    },
    identity::{AccountScope, ProjectId, ResourceId},
    wire::scalar::Duration,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let account = AccountScope::Project(ProjectId::new(
        "11111111-1111-4111-8111-111111111111",
    )?);
    let session = ResourceId::new("55555555-5555-4555-8555-555555555555")?;
    let platform = ResourceId::new("33333333-3333-4333-8333-333333333333")?;
    let opaque = q::JobCircuit::object()?
        .with(q::JobCircuit::QISKIT_CIRCUIT, "opaque-fixture")?;
    let request = q::CreateJob::request("demo", session.as_str(), &opaque, "2s")?;
    let counts = QaasDimensions { qubits: 1, shots: 1, circuits: 1 };
    let limits = QaasDimensions { qubits: 2, shots: 3, circuits: 4 };
    let price = PlanCost::new(CurrencyCode::new("EUR")?, 2, 100, 120)?;
    let review = QaasReview::new(account, QaasChange::CreateJob, &request)
        .evidence(QaasEvidence::Session { id: session, platform })
        .state("running")
        .capacity(platform, counts, limits)
        .duration_limit(Duration::parse("10s")?)
        .priced(price);
    let _intent = Intent::default().sensitive().review_qaas(&review);
    Ok(())
}
```

`Inspect` uses `QaasEvidence::Job` for individual job, circuit and result
reads; `Session` for ACLs and session-filtered jobs; `Process` for process
results; `Booking` for a single booking; `Platform` for platform-filtered
bookings. Leave evidence at `None` for project-only jobs and bookings.
Use the same resource evidence on updates, cancellation or deletion.

## Bounded costs and inputs

- A billable review requires `priced(PlanCost)` and the independent dispatch
  decision must match the risk, currency, scale, positive observed amount
  and ceiling exactly. Check a current whole-operation upper estimate, including
  related resources and any booking terms. Decline if unavailable. Catalog
  money uses exact integers, nonnegative and consistent in currency within a
  platform. The three rate fields exclude free tiers and are not an invoice
  or a quote. A local ceiling cannot change provider billing or enforce a
  provider-side spending cap.
- `GetPlatform` returns `Platform`; `view.qaas_limits(id)` checks that exact
  platform is available and the three advertised maxima are present and
  positive. `view.qaas_compatibility(application, platform)` checks the
  selected application and its `compatible_platform_ids`. These observations
  grant neither capacity nor authority. Supply `Platform` and `available`
  for session creation. Use `Compatibility` and `available` for a process.
  Use `Session` and `running` for a job. New jobs and processes require all
  three positive, independently attested counts within the matching platform
  limits. No count is inferred from opaque contents.
- Check `duration_limit` against the remaining session budget for a job.
  A session needs a positive maximum and a positive idle timeout no longer
  than the maximum if set. PATCH requires `previous_durations` and a fresh
  limit even when only changing metadata. The response is checked against
  the resulting effective settings. Use `model(id)` for an explicit model
  and for a separately verified inherited job model if returned.
- A session's optional `booking_demand` requires `booking(QaasBooking)` for
  the same bookable platform. Check actual bookability, lead time, planning
  horizon, current daily/weekly remaining organization quotas, cancellation
  terms and availability externally. The validator checks the resulting
  start window, ordered RFC 3339 timestamps, elapsed slot against minimum,
  maximum and session duration, and both nonzero quotas. It checks time zone
  syntax, not membership in the time zone database. A requested booking
  is not proof of allocation.

## Transport and lifecycle

These are conservative client limits in addition to the generic bounded
codec. Lengths refer to bytes of the decoded UTF-8 field, not characters,
escaped JSON size or expanded data. The transport envelope has its own cap.

| Value | Local limit |
| --- | --- |
| `JobCircuit` or model `payload` | 256 KiB, nonempty. Exactly one of `perceval_circuit` or `qiskit_circuit`. |
| `parameters`, process `input`, application `input_template`, platform `metadata` | 64 KiB each |
| Job `result_distribution`, individual inline `result` | 256 KiB each |
| Inline results plus URLs per result page | 512 KiB |
| Returned URL, description, progress message | 4,096 bytes each |
| Name, tag, deduplication ID | 255 bytes each; up to 64 distinct tags |
| Compatible platform IDs or attached session IDs | 256 distinct IDs |

Supply serialized strings where the schema expects them. The transport never
decodes an inner workload, executes it, expands it or parses returned result
text. Job results require nonempty inline data or a syntactically checked
HTTPS reference; process results require inline data. Returned references
are sensitive data, never destinations. Validate any separate handoff under
a separate policy, with no inheritance of control-plane credentials. No
automatic download, retry, polling or follow-up action is implemented.

- PATCH must include a change. Approve edits only on a waiting or running
  job, starting or running process/session, or waiting, validating or
  validated booking. Booking edits are description-only.
- Cancel only waiting/running jobs or starting/running processes. The response
  must be `cancelling` or `cancelled`. Intermediate process results can
  remain available. Terminate only starting/running sessions; expect
  `stopping` or `stopped`. Require `include_dependents()` for termination
  (cancels jobs and bookings), session deletion (deletes attached jobs and
  bookings), and process deletion (deletes process data). Delete only
  `stopped` sessions or `completed`, `cancelled` or `error` jobs/processes.
  See the respective operation descriptions in the pinned schema.
- The API can report terminal state by the time a create or update returns.
  Inspect status even after an accepted HTTP 200. Finished-only job duration
  and distribution, process completion time, stopped session counts,
  effective durations and timestamp order are cross-checked. `Process.progress`
  is described as 0 to 1 and typed unsigned integer: when present accept
  0 or 1 only, and require 1 on completed processes. It is not a percentage.
- For `GetJob`, `GetProcess`, `GetSession` and `GetBooking` use
  `request.qaas_task(account, selection)` and a bounded `TaskWaiter`.
  Use a fresh caller selection per exact project, parent, attempt and
  authorization. Feed `request.qaas_observation(account, selection, &reply, ...)`
  only the checked GET response for that selection. Append the parent session
  ID for jobs, application then platform IDs for processes, platform ID for
  sessions and nothing for bookings. Success means `completed`, session
  **readiness** (`running`), or booking **validation** (`validated`).
  Unknown state stops observation without success. Cancelling is pending.
  Local waiter cancellation does not cancel a provider resource.
- Every dispatch is single-use. Respect retained `Retry-After` evidence and
  caller time and observation budgets. A dropped future may have sent the
  request. A malformed response after HTTP success does not prove a failed
  submission. Preserve the attempt, inspect provider state and billing
  independently, and reconcile uncertain delivery before considering a new
  approval. A deduplication ID is not a replay permit. Never resubmit just
  because the job ID or response is missing.

## Offline verification

The [QaaS tests](../crates/cloud-sdk-scaleway/src/control/api/tests/qaas.rs)
use only inert synthetic data and the shared mock transport. They compare
method, target, request body, headers, success and pagination for every row in
blocking, Send async and local async modes. They also cover missing reviews,
identity changes, budget and timing boundaries, malformed/oversize results,
terminal conflicts, 429 responses, uncertain delivery and bounded waiting.

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --features control --lib qaas
cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib qaas
```
