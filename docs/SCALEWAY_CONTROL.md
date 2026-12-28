# Scaleway Control Operations

Enable `control` for the typed control plane. It uses `alloc`, not `std` or
a network runtime. Add `blocking-rustls` or `async-rustls` for a bundled
transport, or use `ControlClient::with_trusted_transport` only with a
trusted implementation that enforces the endpoint and authentication contract.

Start with the [client guide](SCALEWAY_CLIENT.md) for the service and version
catalogue, pagers and waiters. The [cross-service recipes](SCALEWAY_RECIPES.md)
show how to move between product scopes. A
[function archive transfer](SCALEWAY_FUNCTION_ARCHIVES.md) has its own
destination, credential and approval; it does not deploy the code.

The [reviewed inventory](SCALEWAY_SOURCE_INVENTORY.md#december-scope-decision)
admits 1,591 control operations on `api.scaleway.com`. Of these, 142 are
experimental: two corroborated unlisted reads, 18
[Artifact Registry operations](SCALEWAY_SDK_SUPPLEMENT.md) and 122
[other SDK operations](SCALEWAY_SDK_EXPERIMENTAL.md).
Admission is not an implementation count or a guarantee of entitlement.
Neither a version suffix nor an SDK method name determines admission.

## Typed fields

Each binding lives under `cloud_sdk_scaleway::control::<product>::<version>::<interface>`.
The operation provides `request(...)` for compulsory fields, constants
for the remaining fields, `route(locality)`, `RISK`, `EXPERIMENTAL` and `DEPRECATED`.
Nested input structures use `object(...)`. The generator combines schema
requirements, [reviewed SDK fields](SCALEWAY_REQUIRED.md) and stricter
product-specific requirements such as explicit scope. Names and types are checked by
Rust; wire constraints and cross-field or scope checks run before dispatch.

```rust
use cloud_sdk_scaleway::control::{ContractError, Operation,
    account::v3::project::{ListProjects, UpdateProject}};
use cloud_sdk_scaleway::identity::Locality;

let organization = "22222222-2222-4222-8222-222222222222";
let project = "11111111-1111-4111-8111-111111111111";
let first = ListProjects::request(organization)?
    .with(ListProjects::PAGE_SIZE, 20)?
    .with(ListProjects::PAGE, 1)?;
assert_eq!(format!("{first:?}"), "Record([redacted])");
assert!(ListProjects::route(Locality::Global).is_ok());
let rename = UpdateProject::request(project)?.with(UpdateProject::NAME, "Example")?;
assert_eq!(rename.with(UpdateProject::NAME, "Renamed").err(), Some(ContractError::Duplicate));
# Ok::<(), ContractError>(())
```

Omit an optional field by not setting it. Use `with_null` only for an
explicitly nullable JSON property. Arrays use slices, maps use unique
key/value pairs, binary inputs use bytes. Input text, including any
credential, stays in caller-owned storage. Never format request targets,
bodies, credentials or sensitive callback arguments.

## Execute

- Use `read_blocking`, `read_async` or `read_local_async` for ordinary reads.
  No implicit retries, next pages, polls or region changes occur.
- For other operations, call `client.prepare(&request, intent)`. Inspect the
  exact method, target and bytes privately. Call `prepared.review(decision,
  &mut storage)` with a separate [decision and cost review](SCALEWAY_WORKFLOWS.md),
  then `reviewed.authorize(now)`. Keep the handle across the call to
  `execute_blocking`, `execute_async` or `execute_local_async`. Read
  [execution and delivery](SCALEWAY_CONTROL_EXECUTION.md) before handling
  cancellation, server errors or retries.
- `Intent::default()` opts into neither protected reads nor experimental
  operations. Use `sensitive()` and `experimental()` independently as
  required. Product policy can require both even for a listed operation,
  as with [IoT Cloud Twins](SCALEWAY_IOT.md#diagnostics-and-twins).
  Neither supplies cost or destructive authority. Product approvals never
  accumulate: for example, accepting a contract replaces an earlier
  [IAM change review](SCALEWAY_IAM.md), and vice versa.
- All methods return checked HTTP metadata plus a response model specific to
  the operation. For JSON call `response.data()?.get(Model::FIELD)?` to
  distinguish absent, null and present; `required()?` rejects absent and
  null. Access protected text with `inspect`. Redaction does not apply to
  values copied out of a callback. No-content successes have no JSON view.
- An HTTP success is **not** task completion. A decode error or cancellation
  does not imply a failed mutation. Inspect delivery, reconcile the observed
  provider state and obtain new approval before attempting any new mutation.

## Boundaries

The request validator limits traversal to 32 levels, 32,768 values and
8 MiB of input bytes; wire encoding enforces its own target and 8 MiB body
limits. Arrays accept at most 8,192 items, maps 512. The checked response
limit is the lesser of the caller buffer and operation policy. JSON values
use protected storage. Unknown response enum strings remain observable, but
cannot bypass the closed input choices. Follow the [pagination policy](SCALEWAY_PAGINATION.md)
to bind each observation to a stable account, locality, filter and budget.

## Maintaining the catalog

Run `python3 scripts/check_scaleway_drift.py` offline or add `--fetch`
to compare provider sources. After reviewing any changes, regenerate the
[ledger](SCALEWAY_COVERAGE.md), then run
`python3 scripts/generate_scaleway_control.py --write`. The no-argument
command requires an exact match, including pattern bytes and module paths.
Each generated ledger owner must select a product-specific request **and**
response validator; unknown owners are rejected before execution.
The ledger constrains the implementation, but source counts alone do not
establish working calls. Add independent exact-wire and rejection fixtures
and run the feature matrix before extending the active checkpoint.
