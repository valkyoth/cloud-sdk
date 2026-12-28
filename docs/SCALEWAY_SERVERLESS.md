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
  a destination from returned data. No archive transfer is part of this
  control contract. Verify the object, expected size, format, expiry and
  integrity out of band before a separately approved deployment.
- Cron schedules accept five bounded numeric UNIX fields, lists, ranges,
  wildcards and steps. Review recurrence and payload costs. Messaging
  triggers require a literal subject or queue with a matching project
  and reviewed Messaging region. Domain names are lower-case DNS names;
  verify authority and ownership separately. Legacy invocation tokens
  require an exact recipient and future expiry, and are deprecated in
  favor of IAM. Never treat an invocation token as a control credential.
