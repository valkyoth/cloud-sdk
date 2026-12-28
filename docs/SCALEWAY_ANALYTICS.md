# Scaleway analytics control

Enable `control`. The three generated families use regional control clients
at `api.scaleway.com`. Choose the exact documented region and a trusted
transport bound to the reviewed account and service. No credential lookup,
cross-version fallback, SQL, notebook login, Spark submission, object copy,
workflow evaluation or implicit secondary request occurs.

- Use `AccountScope::Unscoped` for regional catalogs only. For inventories
  choose `project_id` on a project client or `organization_id` on an
  organization-only client. Use a project client for all individual resources
  and writes. The organization choice intentionally allows multiple projects.
  Some responses carry only a project ID. The service must enforce membership.
- Keep pages at 1 through 100 items, starting at page 1. Use the actual
  `Page` observation and the original selection with [bounded traversal](SCALEWAY_PAGINATION.md).
  Never derive a new control authority from a returned address.
- For protected operations opt in with `Intent::sensitive()`. For changes
  use `Intent::analytics(project, region, &change)` in addition. This replaces
  any earlier product decision. An ID-only action cannot establish the owner
  or prevent a race. Refresh state, identity, dependencies, IAM, pricing and
  quotas, then review the entire prepared request privately.
- Keep the request and decision alive. Use `review` with independent cost and
  destructive approval where required, `authorize` once, then `execute_blocking`,
  `execute_async` or `execute_local_async`. Retain the dispatch handle through
  cancellation. A decode failure can follow an applied change. Reconcile
  using a fresh read before another decision. Never replay automatically.
- Treat inputs and responses as private. The SDK protects its internal buffers;
  avoid logging inspection callbacks and clear caller-owned copies. Omission
  is distinct from a zero, false or empty collection. Do not send ambiguous
  null patches.
- The local policy intentionally accepts a subset of schema values. Use
  1 through 128 ASCII bytes for names: letters, digits, dot, underscore,
  hyphen and internal spaces, subject to tighter service rules. Keep tags
  distinct (at most 64, each at most 128 bytes). Missing identity or
  inconsistent parent, region, account, SRN or page data fails validation.
  An unrecognized state does not establish readiness or termination.

## Data Warehouse

The [v1beta1 schema](https://www.scaleway.com/en/developers/api/data-warehouse/v1beta1/schema.yml)
maps to `control::datawarehouse::v1beta1::api` (19 operations in `fr-par`).
After checking pricing and the current catalog, choose all dimensions and
network exposure explicitly. For example, to prepare a private deployment:

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};
# fn stage<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     network: ResourceId<'_>, password: &str, version: &str,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, analytics::{Change, warehouse::*}};
use cloud_sdk_scaleway::control::datawarehouse::v1beta1::api::{
    CreateDeployment, CreateDeploymentFields, EndpointSpec, EndpointSpecPrivateNetworkSummary,
};

let private = EndpointSpecPrivateNetworkSummary::object()?
    .with(EndpointSpecPrivateNetworkSummary::PRIVATE_NETWORK_ID, network.as_str())?;
let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &private)?;
let endpoints = [&endpoint];
let request = CreateDeployment::request(CreateDeploymentFields {
    project_id: project.as_str(), name: "sales", version, password,
    replica_count: 2, shard_count: 1, cpu_min: 2, cpu_max: 4, ram_per_cpu: 8,
    endpoints: &endpoints,
})?;
let exposure = [Exposure::Private(network)];
let change = Change::Warehouse(Action::Create {
    name: "sales", version, endpoints: &exposure, kms: None, move_factor: None,
    sizing: Sizing { minimum: 2, maximum: 4, replicas: 2, shards: 1, ram_per_cpu: 8 },
});
let intent = Intent::default().sensitive().analytics(project, region, &change);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

These are client-side safety ceilings, not promises of available capacity:
1 through 256 CPUs, 1 through 16 replicas, 1 through 64 shards, 1 through
128 GB RAM per CPU and 4,096 aggregate CPUs or 65,536 GB aggregate RAM.
Use `warehouse_state()` and `warehouse_sizing()` on fresh deployment views.
A partial resize is checked against the complete reviewed prior and desired
shape. Start requires stopped state and stop requires ready state. Both
send JSON `{}`. Stopping is not a guarantee of zero cost.

- Select 1 through 8 distinct `Exposure` entries. Public access must be
  deliberate. Verify the owning deployment before an endpoint-only delete.
  Optional `move_factor` is in [0, 1]. If using `kms_key_id`, check project,
  symmetric usage, enabled state and key lifecycle independently. The
  encryption choice is creation-only. Omitting that key does not opt in to it.
- Initial and user passwords require 12 through 128 bytes locally. Review
  administrator grants and password rotation separately. Use `CreateUser`
  with explicit `is_admin`. For users and databases start with a lowercase
  ASCII letter and use only letters, digits, underscores or hyphens, at
  most 64 bytes. `DeleteUser` sends JSON `{}`; `DeleteDatabase`
  and `DeleteEndpoint` have no request body. All three require an empty 204.
  `DeleteDeployment` instead returns a deployment representation. Independently
  protect data and check in-flight work before any destructive change.
- `GetDeploymentCertificate` uses protected JSON `File` data, not a raw
  download. One PEM certificate or binary DER under an appropriate media
  type is bounded to 32 KiB of DER, with 64 KiB of outer base64 text.
  Framing is not X.509 authentication. Verify independently before trust.

## Data Lab

The [v1beta1 schema](https://www.scaleway.com/en/developers/api/data-lab/v1beta1/schema.yml)
maps to `control::datalab::v1beta1::api` (8 operations in `fr-par` and
`it-mil`). Regional Spark cluster, notebook version and node type catalogs
are observations. Confirm end-of-life, beta, stock, disabled flags, target,
GPU and CPU pricing before creating a cluster. Use `CreateDatalabFields`
to set the project, main node, worker group, notebook, Spark version,
private network and `sbs_5k` volume explicitly. The local limits are
1 through 256 workers and 1,000,000,000 through 64,000,000,000,000
persistent bytes. Check `cluster_state()` before scaling.

The optional `srn` on cluster versions, notebook versions and node types
has a `reference_status()`. `Absent` means no reference was supplied.
`Canonical` requires a matching [Scaleway SRN](https://www.scaleway.com/en/developers/api/).
Only these three Paris catalogs may expose `UnrecognizedPartition`:
the schema admits other partition strings, but the SDK accepts only a
bounded lowercase DNS-style suffix, an explicit matching `fr-par` region
and the exact service, row kind and name or version. This is inert text,
not an SRN, destination, IAM target or authority to act. Never rewrite its
partition. Provisioned clusters and all other routes remain strict.
See [live check limitations](SCALEWAY_LIVE.md#diagnostic-and-verification).

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::{ProjectId, Region};
# use cloud_sdk_scaleway::control::analytics::lab::Existing;
# fn resize<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     cluster: Existing<'_>, desired: u32,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, analytics::{Change, lab::Action}};
use cloud_sdk_scaleway::control::datalab::v1beta1::api::UpdateDatalab;

let request = UpdateDatalab::request(cluster.id.as_str())?
    .with(UpdateDatalab::NODE_COUNT, desired)?;
let change = Change::Lab(Action::Update(cluster, Some(desired)));
let prepared = client.prepare(&request, Intent::default().analytics(project, region, &change))?;
# let _ = prepared;
# Ok(())
# }
```

Review active jobs, network and persistent data before deletion. A deleting
state does not confirm completion. Returned Spark and notebook URLs are not
transport destinations. The pinned control ledger defines no separate Spark
session or notebook job routes. No data-plane credentials are transferred.

## Data Orchestrator

The [v1alpha2 schema](https://www.scaleway.com/en/developers/api/data-orchestrator/v1alpha2/schema.yml)
maps to `control::data_orchestrator::v1alpha2::api` (13 regional operations
in `fr-par`). The URL service is `data-orchestrator`. The public beta
product label does not change the wire version.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::{ProjectId, Region};
# use cloud_sdk_scaleway::control::analytics::orchestrator::Snapshot;
# fn start<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     current: Snapshot<'_>,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, analytics::{Change, orchestrator::Action}};
use cloud_sdk_scaleway::control::data_orchestrator::v1alpha2::api::StartWorkflowDefinition;

let request = StartWorkflowDefinition::request(current.definition.as_str())?
    .with(StartWorkflowDefinition::VERBOSE, false)?;
let change = Change::Workflow(Action::Start {
    source: current, verbose: Some(false), variables: None,
});
let intent = Intent::default().sensitive().analytics(project, region, &change);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

1. Validate the Open Workflow DSL and review every task, dependency,
   external destination, storage permission and cost independently. The SDK
   checks bounded text (128 KiB) and exact review bytes, not YAML semantics.
   Keep credentials out of DSL, task URLs and ordinary environment data.
   Use authorized service-side secret references where supported. No parser
   executes instructions, resolves includes or retrieves logs.
2. `CreateWorkflowDefinition` needs an explicit timeout up to 86,400
   seconds and a named initial version containing the reviewed DSL.
   Environment keys are reviewed in sorted order. Use at most 128 names,
   32 KiB per value and 128 KiB in total. An empty map is a deliberate
   replacement. Contextual run responses may also include inherited keys.
3. For automatic execution, specify all five numeric UNIX fields, timezone
   and overlap choice. Validate actual cadence and timezone transitions
   separately. `BufferAll` may build an unbounded queue and `AllowAll` may
   run concurrently. Neither timeout nor cost approval caps future firings.
   Omission in a patch does not remove a schedule. The schema provides no
   explicit null-clear contract for the schedule object.
4. Refresh the selected live version immediately before start. A start
   can race another edit: only the definition ID goes on the route.
   A mismatch during response validation can follow a real launch.
   Verify the parent of a version-only update, especially when editing
   the current version of a recurring workflow.
5. The SDK checks at most 64 versions and 128 tasks per run. Resolved
   inputs require verbose mode and valid JSON up to 16 KiB. Outputs are
   bounded to 32 KiB, errors to 4 KiB and combined diagnostics to 128 KiB.
   Do not log values or follow any diagnostic address. Use `workflow_state()`
   to distinguish pausing from paused, and interrupting from interrupted.
   Termination requires terminal status and termination time. Pause, resume
   and terminate send `{}`; a checked acknowledgment does not roll back
   external effects. Re-read state before resuming or deleting. Deleting a
   run requires confirmed termination, not a pending termination request.
6. Use strictly increasing creation-time bounds. Run listings are checked
   against the requested status, trigger type and definition identity.
   The workflow definition's `last_run` includes no trigger type, so
   the service applies that list filter. Fetch a specific run to verify
   its trigger before acting on it.
