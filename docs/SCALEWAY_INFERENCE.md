# Dedicated inference and AI consumption management

Enable `cloud-sdk-scaleway/control`. C71 covers 18 control operations on
`api.scaleway.com` with control authentication, not the execution API on
`api.scaleway.ai`. No prompt, token generation, model invocation, storage
download, endpoint discovery by DNS or automatic follow-up request is performed.

| Generated module | Locked API | Scope |
| --- | --- | --- |
| `control::inference::v1::api` | [Dedicated inference v1](https://www.scaleway.com/en/developers/api/inference/v1/schema.yml) | 16 operations at `/inference/v1/regions/fr-par` |
| `control::generative_apis::v1::api` | [Consumption limits v1](https://www.scaleway.com/en/developers/api/generative-apis-consumption-limits/v1/schema.yml) | GET and PATCH at `/generative-apis/v1/consumption-limits`, global |

The [source inventory](SCALEWAY_SOURCE_INVENTORY.md) lists the separate
consumption-limits schema. It was [previously unlisted](SCALEWAY_SCOPE_RESEARCH.md).
The locked ledger supports both operations with `X-Auth-Token`, not a
serverless bearer token. No SDK method or execution route is substituted.

The operation schemas take precedence over conflicting introductory examples:
`node_type_name`, `public_network`, `page_size`, body `total_count` and equal
`min_size` and `max_size`. `CreateEndpoint` takes `deployment_id` and
`endpoint`, not a project field. There is no separate list-endpoints route:
read the parent deployment. Use the generated operations and
[typed control client](SCALEWAY_CONTROL.md), never a returned URL, for control.

## Inventory

Only `ListNodeTypes` can omit `Intent::sensitive()`. Set its required
`include_disabled_types` explicitly, even when false. Bind `ListModels`,
`ListDeployments` and `ListConsumptionLimits` to the client's project via
`project_id`. For organization-wide inventory use an organization-only client
and `organization_id`. Dedicated objects have a project but do not prove
organization membership. Limit rows carry both IDs. Use one scope filter
only for consumption limits.

```rust
use cloud_sdk_scaleway::{
    control::{
        ContractError, Intent, Operation,
        inference::v1::api::{ListModels, ListNodeTypes},
        generative_apis::v1::api::ListConsumptionLimits,
    },
    identity::{Locality, Region},
};

let project = "11111111-1111-4111-8111-111111111111";
let _regional = ListModels::route(Locality::Regional(Region::FrPar))?;
let _nodes = ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE_SIZE, 25)?;
let _models = ListModels::request()?.with(ListModels::PROJECT_ID, project)?
    .with(ListModels::TAGS, &["demo", "tier 2"])?.with(ListModels::PAGE, 1)?;
let _global = ListConsumptionLimits::route(Locality::Global)?;
let _limits = ListConsumptionLimits::request()?
    .with(ListConsumptionLimits::PROJECT_ID, project)?
    .with(ListConsumptionLimits::MODEL_ID, "qwen3.8-audio")?;
let _read = Intent::default().sensitive();
# Ok::<(), ContractError>(())
```

All requested tags must be present on a returned deployment or model.
All lists take a positive `page` and a `page_size` from 1 to 100. Inspect
`ControlResponse::page()` and preserve the original selection throughout a
[bounded traversal](SCALEWAY_PAGINATION.md). Do not use a partial listing to
infer absence. Optional SRNs must identify the same object and locality.
A successful response is an observation, **not** a guarantee of readiness.

## Model sources and credentials

Use `control::dedicated_ai::InferenceReview` with `Intent::inference`. This
replaces any previous product approval. It does not grant transport authority.
`VerifyModel` can trigger a service-side read, even though no project is
serialized in its body. `CreateModel` is a separate billable import. Both
require a caller-approved `SourceReview` bound to the client's project.
Check ownership, storage location, permissions, immutable contents and cost
independently. The locked `ModelSource` defines a URL and optional secret,
not a protocol allowlist. This SDK deliberately accepts only these syntaxes:

- `s3://bucket/key` or regional Scaleway Object Storage HTTPS URLs in path
  or virtual-hosted form. A prefix can have a trailing slash.
- `https://huggingface.co/owner/repository`.

These are a local policy, not a claim that the service accepts every such
location. Use only a service-supported source. Paths use unreserved segments,
not escapes, queries, credentials or relative components. URL length is capped
at 2048 bytes. Never put a control token in `ModelSource::SECRET`. Supply
only a dedicated credential scoped to this source (1 to 8192 visible ASCII
bytes); keep its storage protected, borrow the very same slice for approval
and the generated field, and clear the caller's copy after use.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{
        ContractError, ControlClient, Intent,
        dedicated_ai::{InferenceReview, SourceReview},
        inference::v1::api::{ModelSource, VerifyModel},
    },
    identity::ProjectId,
};

fn check_source<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, reviewed_url: &str,
    source_credential: &str, maximum_bytes: u64,
) -> Result<(), ContractError> {
    let source = ModelSource::object()?.with(ModelSource::URL, reviewed_url)?
        .with(ModelSource::SECRET, source_credential)?;
    let request = VerifyModel::request(&source)?;
    let choice = InferenceReview::Verify(SourceReview {
        project, url: reviewed_url, secret: Some(source_credential), maximum_bytes,
    });
    let _prepared = client.prepare(&request, Intent::default().sensitive().inference(&choice))?;
    Ok(())
}
```

`VerifyModel` returns a size and supported nodes, **not** a source ID or
content digest. For `InferenceReview::Import { source, name, verified }`,
attest that the checked report came from exactly this source. Require an
allowed option and a reported size within `maximum_bytes`. The size check
does not cap provider traffic or prove file integrity. Poll `GetModel`
separately. When `has_eula` is true, use `ReadTerms(&model)` to retrieve
`GetModelEula` before considering any acceptance. The terms also lack a
response model ID, so bind the actual reviewed call to its model yourself.
Use `DeleteUnusedModel` only after checking no deployment depends on this
model. `DeleteModel` returns an empty 204, not a model.

## Deployment and network review

A `Capacity` pins the ready `GetModel` result, a `ListNodeTypes` page, node
type, precision and target replicas. New capacity requires enabled stock.
Low stock and beta offers each require explicit consent. Downsizing does
not reserve additional inventory. A quantization must be listed as allowed
with nonzero context on the selected node. Without explicit quantization the
review must match native precision or the previous explicit setting on update.
A licensed model requires a separate `Acceptance` and, at creation, explicit
`accept_eula: true`. A change to another licensed model must have been accepted
already; PATCH has no terms field. Never infer license acceptance from a GET.

The example prepares one **private, IAM-protected** deployment of an
unlicensed model. The inputs must come from an independent review of the
model, access, capacity, current pricing and validity window. No dispatch
takes place. For a licensed model, bind the exact model and terms in the
review and explicitly set `CreateDeployment::ACCEPT_EULA` on the request.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{
        ControlClient, ControlResponse, Intent,
        dedicated_ai::{Capacity, Exposure, InferenceReview},
        execute::{Approval, Decision, PermitContext, PermitValidity, PlanCost, PlanStorage, RemoteState},
        inference::v1::api::{
            CreateDeployment, EndpointPrivateNetworkDetailsInput as Private,
            EndpointSpec, GetModel, ListNodeTypes,
        },
    },
    identity::{ProjectId, ResourceId},
};

fn prepare_pool<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, model_id: ResourceId<'_>,
    network: ResourceId<'_>, model: &ControlResponse<GetModel>,
    offers: &ControlResponse<ListNodeTypes>, cost: PlanCost, remote: RemoteState,
    context: PermitContext<'_>, validity: PermitValidity,
) -> Result<(), Box<dyn core::error::Error>> {
    let details = Private::object()?.with(Private::PRIVATE_NETWORK_ID, network.as_str())?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &details)?;
    let specs = [&endpoint];
    let request = CreateDeployment::request(
        "demo-1", project.as_str(), model_id.as_str(), "L4", 2, 2, &specs,
    )?;
    let capacity = Capacity {
        model, offers, node_type: "L4", replicas: 2, quantization_bits: None,
        allow_beta: false, allow_low_stock: false, accepted: None,
    };
    let networks = [Exposure { private_network: Some(network), disable_auth: false }];
    let choice = InferenceReview::Create { name: "demo-1", capacity, endpoints: &networks };
    let prepared = client.prepare(&request, Intent::default().sensitive().inference(&choice))?;
    let mut storage = PlanStorage::new();
    let _plan = prepared.review(Decision::Confirm {
        approval: Approval::BillableDestructive(cost), remote, context, validity,
    }, &mut storage)?;
    Ok(())
}
```

Use a fresh `GetDeployment` before `UpdateDeployment`. Submit both size
fields together to change the positive, fixed target. The current count
may lag while scaling. Never treat `creating`, `deploying` or `scaling` as
ready; refresh before another action. A checked failure state allows
cleanup, not an ordinary update. `DeleteDeployment` returns a deployment
in `deleting` or `deleted` state with HTTP 200. Reconcile separately.

Each `Exposure` binds a single network and `disable_auth`. Omitted
`disable_auth` is false. **None for the network means public**; true for
`disable_auth` allows unauthenticated access on the selected network.
Independently verify that a private network belongs to the project and
region. At least one endpoint must remain. This profile permits one
endpoint per network, up to 32. It also bounds tags to 128, support groups
to 64, nodes per group to 128 and precision options per node to 32.

- `AddEndpoint` binds `CreateEndpoint` to the reviewed deployment.
  `Authentication` binds `UpdateEndpoint` to an existing endpoint ID and
  new auth choice. These responses have no parent ID. Verify associations
  again with `GetDeployment`. `RemoveEndpoint` binds `DeleteEndpoint` to one
  existing endpoint and requires an empty 204.
- `Certificate` permits `GetDeploymentCertificate` only for a deployment
  with a private network. The checked JSON file contains at most 65,536
  base64 bytes for a single PEM certificate. Its name is not a path.
  Envelope and DER framing checks are **not** X.509 validation, association
  proof or trust installation. Treat endpoint URLs as untrusted data.

## Global limits

`SetConsumptionLimits` uses a model **name**, not a dedicated UUID. Use an
organization-and-project client and a fresh `ListConsumptionLimits` page
containing that tuple. This API manages per-minute project rate limits and
per-principal daily and monthly budgets, in `token` or `audio_second` units.
Only active project rates must fit within the organization rate. Disabling
or increasing a limit can expose spend. Identify the exact generated change
records independently and borrow those same records for approval and request.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{
        ContractError, ControlClient, ControlResponse, Intent,
        dedicated_ai::InferenceReview,
        generative_apis::v1::api::{
            LimitInput, ListConsumptionLimits, SetConsumptionLimits,
            SetConsumptionLimitsRequestSetConsumptionLimits as Change,
        },
    },
    identity::ProjectId,
};

fn prepare_budget<T: BoundTransport>(
    client: &ControlClient<'_, T>, current: &ControlResponse<ListConsumptionLimits>,
    project: ProjectId<'_>, model: &str, daily_tokens: i64,
) -> Result<(), ContractError> {
    let daily = LimitInput::object()?.with(LimitInput::ENABLED, true)?
        .with(LimitInput::VALUE, daily_tokens)?;
    let token = Change::object()?.with(Change::PROCESSING_UNIT, "token")?
        .with(Change::USER_DAILY_BUDGET, &daily)?;
    let changes = [&token];
    let choice = InferenceReview::Limits { current, project, model, changes: &changes };
    let request = SetConsumptionLimits::request(model, project.as_str(), &changes)?;
    let _prepared = client.prepare(&request, Intent::default().sensitive().inference(&choice))?;
    Ok(())
}
```

PATCH preserves omitted fields and processing units. Send `enabled` with
every edit, including value-only changes. To disable, send `enabled: false`
without a value. The checked response may retain the prior amount or reset
it to zero for that disabled limit. Negative amounts, duplicate or absent
units, quota drift, incomplete policies and changes to omitted limits fail.

## Execution

Use the common control workflow and the exact operation risk. Verification
is a mutation; imports and endpoint creation are billable mutations.
Deployment creation, updates and limit edits require billable-destructive
approval. IAM changes and deletes require destructive approval. Validate
remote preconditions and costs independently; these schemas offer neither
atomic compare-and-set nor a price quote. Review the exact sensitive bytes
without logging. Authorize one attempt via blocking, Send async or local
async execution. A cancellation or invalid success body can follow a real
write. Reconcile before any retry; the SDK never retries or invokes a model
on the strength of a management response.
