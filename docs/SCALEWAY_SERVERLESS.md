# Scaleway Serverless

Use `control` and a trusted `ControlClient` bound to the exact
`Locality::Regional` route and reviewed project (optionally with its
organization). Use a separate unscoped regional client for
`ListFunctionRuntimes`. Project-wide inventories require an explicit
matching project filter. Other collections use the exact namespace, workload
or other documented parent. Start at page 1, use sizes 1 through 100 and
feed actual counts and totals to the [same scoped traversal](SCALEWAY_PAGINATION.md).
There is no cross-version fallback.

For protected operations use `Intent::sensitive()`. For changes and archive
URL retrieval additionally use `Intent::serverless(project, region, track,
&change)`. The review replaces any previous product approval. Keep the
request and review inputs alive through execution. Independently check
ownership, region, current state, configuration and costs first: an ID-only
route does not prove access or membership. Confirm the whole prepared
request privately, including code, settings and environment. Do not log
`Prepared::inspect` or `Observed::inspect` values.

Supply an independent `review` decision with the correct risk, cost and
preconditions. Authorize once, then use `execute_blocking`, `execute_async`
or `execute_local_async`. Retain the dispatch handle across cancellation.
Even a checked response may fail decoding after a change. Re-read state and
reconcile before a fresh decision; do not retry an uncertain operation.

## Functions v1beta1

The 32 pre-GA [Functions operations](https://www.scaleway.com/en/developers/api/serverless-functions/v1beta1/schema.yml)
are in `control::functions::v1beta1::api`. A function creation requires
an explicit `privacy` choice because the default permits public invocation.
Runtime inventory, examples and endpoint strings are data. The SDK never
compiles or executes code or calls the application.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};
# fn stage<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     namespace: &str, approved_namespace: ResourceId<'_>,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, functions::v1beta1::api::CreateFunction};
use cloud_sdk_scaleway::control::serverless::{Change, Policy, Track};

let request = CreateFunction::request("runner", namespace, "python312", "private")?
    .with(CreateFunction::MIN_SCALE, 0)?
    .with(CreateFunction::MAX_SCALE, 2)?
    .with(CreateFunction::TIMEOUT, "30s")?;
let settings = Policy {
    minimum: Some(0), maximum: Some(2), timeout: Some("30s"),
    privacy: Some("private"), ..Policy::default()
};
let review = Change::CreateFunction(approved_namespace, "runner", "python312", settings);
let intent = Intent::default().sensitive()
    .serverless(project, region, Track::FunctionsBeta1, &review);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

Review the selected runtime's current support and handler conventions
independently. The SDK's local bounds are 0 to 100 minimum replicas,
1 to 100 maximum, positive deadlines through 3,600 seconds, and 128 through
4,096 MB when specified. These are conservative input policies, not a
guarantee of availability. A positive minimum can cause continuous charges.
Verify scale changes against the prior setting if patching only one side.

- `Workload` binds the exact ID, namespace and previously observed
  `deployment()`. Only created, ready and failed states allow another
  workload change. Namespace updates require readiness. Review all dependents
  before namespace deletion. Shared variables and credentials may affect
  every workload. A fresh read cannot exclude a competing deployment.
- `UpdateFunction` defaults to automatic redeployment. Review omission as
  `Redeploy::Automatic`, explicit `true` as `Now`, or `false` as `StageOnly`.
  `DeployFunction` is a separate billable destructive action with JSON `{}`.
  Pending, created, deleting, locked and unknown are not ready. Check
  `deployment()` and provider diagnostics again after any asynchronous change.
- `Environment::plain` binds names in sorted wire order, including explicit
  empty-map replacement. `SecretEdit::Set` requires a nonempty protected
  value. `Remove` requires an update with just the key, never null. Omitted
  secrets are unchanged. Limit each set to 128 distinct names and 128 KiB;
  individual values are bounded to 32 KiB. Returned hashes are observations,
  not proof of the new plaintext. Verify the service separately. The shared
  execution and JSON owners protect and clear internal storage. Clear
  caller-owned inputs and inspection copies separately.
- `GetFunctionUploadURL` requires `Change::Upload` with exact byte count
  (1 through 100 MiB) and independently approved `S3Address::Path` or
  `VirtualHosted` bucket. `Download` is separate. Only canonical HTTPS
  object targets on the reviewed regional storage origin are admitted.
  Header metadata is bounded to single content length/type or checksum
  values. Never forward a control token, print a signed URL, or construct
  a destination from returned data. The [archive transfer](SCALEWAY_FUNCTION_ARCHIVES.md)
  has its own execution approval. Verify the object, expected size, format, expiry and
  integrity out of band before a separately approved deployment.
- Cron schedules accept five bounded numeric UNIX fields, lists, ranges,
  wildcards and steps. Review recurrence and payload costs. Messaging
  triggers require a literal subject or queue with a matching project
  and reviewed Messaging region. Domain names are lower-case DNS names;
  verify authority and ownership separately. Legacy invocation tokens
  require an exact recipient and future expiry, and are deprecated in
  favor of IAM. Never treat an invocation token as a control credential.

## Containers

Use `control::containers::v1::api` ([22 GA operations](https://www.scaleway.com/en/developers/api/serverless-containers/v1/schema.yml))
or `control::containers::v1beta1::api` ([29 beta operations](https://www.scaleway.com/en/developers/api/serverless-containers/v1beta1/schema.yml)).
Use `Change::Container` for deployment and GA routing changes. Namespace
and domain decisions are shared, but every decision is track-specific.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};
# fn create<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     namespace: &str, approved_namespace: ResourceId<'_>, image: &str,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, containers::v1::api::CreateContainer};
use cloud_sdk_scaleway::control::serverless::{
    Change, ContainerChange, ContainerPolicy, Policy, Track,
};

let request = CreateContainer::request(namespace, "worker", "private", image)?
    .with(CreateContainer::MEMORY_LIMIT_BYTES, 268_435_456)?
    .with(CreateContainer::ENABLE_DEFAULT_PUBLIC_ENDPOINT, false)?;
let policy = ContainerPolicy {
    image: Some(image), memory_bytes: Some(268_435_456),
    default_public: Some(false),
    settings: Policy { privacy: Some("private"), ..Policy::default() },
    ..ContainerPolicy::default()
};
let review = Change::Container(ContainerChange::Create(approved_namespace, "worker", &policy));
let intent = Intent::default().sensitive()
    .serverless(project, region, Track::ContainersV1, &review);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

Review the independently trusted registry namespace and repository, project,
digest and permissions. This profile requires the same-region Scaleway
registry with an explicit tag or lower-case SHA-256 digest. Tags can move.
Embedded credentials, arbitrary registries and implicit tags are rejected.
No registry credential lookup, image transfer or command execution occurs.
`Rollout` binds the reviewed image and checks the returned reference, but
the action itself sends only `{}`; a concurrent replacement can still deploy.
Use `deployment()` on the returned resource and reconcile asynchronously.

- GA uses `image`, bytes for memory and storage and `mvcpu_limit`. Creation
  uses `https_connections_only`, updates `https_connection_only`. A private
  endpoint requires the network in the review and request. Separately
  consider VPC-wide access, the default public endpoint, custom domains
  and application privacy. GA protected environment maps are replacements;
  review every key or authorize empty replacement via `SecretEdit::ClearMap`.
  Never log the returned map. Update liveness uses `ContainerProbeInput`
  and startup uses `UpdateContainerRequestProbe`.
- Beta uses `registry_image`, MB limits, `cpu_limit`, `http_option`, health
  checks, per-key secret edits and legacy cron, token and Messaging routes.
  The deprecated `redeploy: false` does not guarantee staging, so it is
  rejected. Treat every update as a rollout. Beta uses `DeployContainer`;
  GA uses `RedeployContainer`. The deprecated beta namespace VPC switch
  is not evidence of isolation.
- GA `CreateTrigger::request(container_id, name, &destination)` requires
  a relative HTTP path and lower-case method plus one source. Review
  `Target` and `TriggerSource`. Supply complete routing fields when changing
  a source or destination. Review existing settings even on metadata edits.
  For cron, use a numeric schedule and a reviewed timezone (syntax only).
  Headers are limited to Accept and Content-Type with simple media types.
  For SQS use the exact regional endpoint and project queue URL. NATS
  accepts one regional Messaging server with a literal subject. Treat
  supplied service-specific authentication material as private, never
  reuse control credentials, and check its ownership and permissions
  separately. No messaging, token exchange or invocation is performed.
- `GetPrivateEndpointCertificateAuthority` uses a JSON `File` with bounded
  base64 PEM content. It is not a raw download. Only framing is checked;
  authenticate the certificate independently before trusting it. No trust
  store changes, URL following or file writes occur.

## Jobs

The `control::serverless_jobs` module has [14 v1alpha1 operations](https://www.scaleway.com/en/developers/api/serverless-jobs/v1alpha1/schema.yml)
and [19 v1alpha2 operations](https://www.scaleway.com/en/developers/api/serverless-jobs/v1alpha2/schema.yml).
The URL service is `serverless-jobs`. Both tracks use regional control
authentication only. There is no invocation endpoint, image pull, Secret
Manager value retrieval, log fetch or storage transfer. Writes use JSON
(including `{}` for stop); deletes require an empty 204. A deletion
acknowledgment is not a representation or proof that dependent work stopped.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};
# fn stage_job<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     definition: &str, observed_definition: ResourceId<'_>, checked_retries: u32,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, serverless_jobs::v1alpha2::api::StartJobDefinition};
use cloud_sdk_scaleway::control::serverless::{Change, JobChange, Track};

let request = StartJobDefinition::request(definition, 2)?
    .with(StartJobDefinition::ARGS, &["reports"])?;
let review = Change::Job(JobChange::Start {
    definition: observed_definition, replicas: 2, retries: checked_retries,
    variables: None,
});
let intent = Intent::default().sensitive()
    .serverless(project, region, Track::JobsAlpha2, &review);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

1. Refresh the definition and check project, image, secret references,
   network, command, existing schedules and retry settings independently.
   Bind `JobChange::Create` or `Update` to an exact `JobPolicy`. Creation
   takes an explicit `job_timeout` (positive through 86,400 seconds).
   Local bounds are 1 to 16,000 CPU units, 128 to 32,768 MiB memory and
   1 to 1,048,576 MiB storage when set. Alpha2 requires storage and uses
   mvCPU. Check actual provider offerings separately. Both tracks accept
   definition cron; specify both expression and timezone. Alpha2 also has
   separate recurring triggers: inventory both to avoid duplicate charges.
   Review the full cadence, timezone transitions and concurrency. The SDK
   checks syntax, not timezone existence or the next execution time.
2. Review every argument and environment value in private. Alpha1 uses
   `command`. Alpha2 can use `startup_command` and `args`; never mix the
   startup array with the deprecated command. The service can expand
   environment and secret data in arguments. Do not log them. Plain
   environment overrides are bound by key and checked against the response.
3. Use `JobChange::Attach` with ordered `JobSecret` references. Pin a
   positive numeric manager version and either a file path inside the job
   or a variable name. Batches allow 1 through 64 distinct destinations.
   Match returned references by mount, independently of order. Lists of
   secrets must be complete, not paginated. Alpha1 nests references under
   the definition; alpha2 uses standalone reference IDs, including for
   unlinking. Check the owning definition immediately before an ID-only
   operation. `Detach` does not delete the Secret Manager object.
4. Review the exact replica count and provider retry allowance. Alpha1
   uses zero retries. Alpha2 permits at most 10 per replica, with a local
   ceiling of 100 total attempts per start. This is a local review limit,
   not a remote quota or a limit on future cron firings. No SDK retry
   occurs. Validate all returned run IDs. A partial batch or decode error
   can follow an actual launch. Reconcile with `ListJobRuns` filtered by
   project or definition and check each run independently.
5. For cancellation, bind `JobChange::Stop` to a freshly observed active
   `run_state()`, definition and run ID. Keep the delivery record. After
   dispatch, recheck `GetJobRun`. `run_outcome()` stays `Unconfirmed` until
   sufficient terminal evidence exists. Alpha1 `canceled` or alpha2
   `interrupted` needs a termination timestamp; `interrupting` is pending.
   Success needs termination and exit code zero. Normal completion or
   failure may race a stop. Never replay a stop based solely on a timeout.
