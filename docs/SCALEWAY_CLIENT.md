# Using the Scaleway client

## Install

After publication, choose one setup in your application's Cargo project.
For a local checkout, use the paths in the [provider README](../crates/cloud-sdk-scaleway/README.md)
with the same feature selection. The examples import
`cloud_sdk` directly for pagination, polling and transport types, so add
`cloud-sdk` alongside `cloud-sdk-scaleway`. A transitive dependency alone
does not make it available to your code.

**Blocking** (including the project traversal below):

```sh
cargo add cloud-sdk-scaleway --features control,blocking-rustls
cargo add cloud-sdk --no-default-features
```

**Async** (including the job observer below):

```sh
cargo add cloud-sdk-scaleway --features control,async-rustls
cargo add cloud-sdk --no-default-features
```

Enable both transport features to compile both native examples in one
application. Run native async calls inside a Tokio runtime supplied by the
application. The bundled transports support Linux, macOS, Windows and
FreeBSD. Keep blocking calls off the async runtime.

With a trusted application transport, keep `control` and omit both native
features. `control` includes `alloc`; `alloc` alone does not provide typed
operations. See [control operations](SCALEWAY_CONTROL.md). Never let a
tenant, response field, redirect or stored URL select the destination
for credentials.

## Choose a service and version

For this example, only the provider's `control` feature is needed.
Use exact operation types. Catalogue lookup does not prepare a request
or authorize access. It includes customer SDK operations requiring
`Intent::experimental()`; this opt-in is separate from beta/alpha status.
Inspect `OperationInfo::deprecated()` or the typed `Operation::DEPRECATED`
before choosing a route. A deprecated operation is still addressable in
this snapshot, but might be withdrawn upstream. There is no automatic
version substitution. Prefer a current interface for new integrations.

```rust
use cloud_sdk_scaleway::{
    control::{Operation, OperationInfo, find_operation, operations,
        account::v3::project::ListProjects},
    identity::{Locality, ReleaseTrack},
};

let projects = OperationInfo::of::<ListProjects>();
assert_eq!(projects.track(), ReleaseTrack::Stable);
assert!(projects.localities().admits(Locality::Global));
assert!(!projects.experimental());
assert!(!projects.deprecated());
assert_eq!(find_operation(ListProjects::ID).map(OperationInfo::id), Some(projects.id()));
assert!(operations().any(|entry| entry.service() == projects.service()));
```

An organization-scoped token and a project-scoped token are not interchangeable.
Use the organization's account client to discover projects, compare the ID to
a separate allowlist, then construct the project client's route for the
intended service and region or zone. Never use a display name as authority.
Keep provider-issued object, registry and data-source credentials separate.

## Traverse projects

This example uses `control,blocking-rustls`. Use `pages` for uncharged,
countable control-plane GETs. It consumes an immutable selection
**without** page, size or token fields. The one exception is
[`ListInboundTransfers`](SCALEWAY_DNS.md): pass the required `page = 1`
to its constructor; the pager controls all subsequent pages.
Set filters and sort order once.
Each step sends at most one checked request, never prefetches,
and returns `None` only on normal completion. Apply caller rate admission and a
deadline **before every step**. Example functions below are compiled offline;
the examples do not read credentials or call the provider in documentation tests.

```rust
use cloud_sdk::pagination::PaginationLimits;
use cloud_sdk_scaleway::{
    control::{ControlClient, Intent, Operation, PageStorage, RequestTimeouts,
        account::v3::project::ListProjects, execute::WallClockTimestamp},
    credentials::XAuthToken,
    identity::{AccountScope, Locality, OrganizationId},
    progress::PageLimits,
};
use core::time::Duration;

type Error = Box<dyn core::error::Error>;

pub fn count(
    organization: &str, secret: &mut [u8],
    mut admit: impl FnMut() -> Result<WallClockTimestamp, Error>,
) -> Result<u64, Error> {
    let key = XAuthToken::from_mut_bytes(secret)?;
    let scope = AccountScope::Organization(OrganizationId::new(organization)?);
    let timeouts = RequestTimeouts::new(Duration::from_secs(10), Duration::from_secs(3))?;
    let client = ControlClient::blocking(
        ListProjects::route(Locality::Global)?, scope, key, timeouts,
    )?;
    let limits = PageLimits::new(PaginationLimits::new(20, 500, 256)?, 4_194_304)?;
    let mut pager = client.pages(ListProjects::request(organization)?,
        Intent::default(), 25, limits, PageStorage::Numbered)?;
    let mut body = vec![0; 524_288];
    let mut headers = [0; 8_192];
    while !pager.progress().complete {
        let Some(_page) = pager.next_blocking(admit()?, &mut body, &mut headers)? else {
            return Err("unexpected end of project listing".into());
        };
        // Process this checked page before requesting another one.
    }
    Ok(pager.progress().items)
}
```

For `Pagination::PageToken` supply `PageStorage::Cursor { current, history }`
with independent mutable buffers. Reserve at least the maximum cursor size in
`current` and the neutral history budget (at most the request count times
the maximum cursor size plus **34 bytes per token**) in `history`. Both
buffers are cleared on entry and drop. Do not copy opaque tokens to logs.
The SDK retains exact history, rejects repeated tokens and encodes a
continuation as a single query value. See [pagination](SCALEWAY_PAGINATION.md)
for stable totals and limits. `Pagination::PerPage` uses numbered storage.
`Pagination::File` is different: request the desired invoice export page
directly. Its file size cannot tell you whether another export exists.

`next_async` and `next_local_async` have the same limits and error phases.
Once polled, cancellation stops the traversal instead of skipping or
resubmitting a page. An error is not completion. Do not sum pages from
separate traversals as though they belonged to one snapshot.

## Observe a job

This example uses `control,async-rustls`. A job run is separate from its
definition. Use the same version as the original run. Verify its actual
run ID, parent definition and creation timestamp before starting the
waiter. The following observes an existing resource. It cannot start a job.

```rust
use cloud_sdk::{
    action_polling::{ActionPollLimits, ExponentialBackoff},
    retry::{MonotonicDuration as Ticks, MonotonicInstant as At},
};
use cloud_sdk_scaleway::{
    control::{ControlClient, Intent, JobObservation, JobPolling, Operation,
        RequestTimeouts, execute::WallClockTimestamp, serverless_jobs::v1alpha2::api::GetJobRun},
    credentials::XAuthToken,
    identity::{AccountScope, Locality, ProjectId, Region, ResourceId},
    wire::scalar::Timestamp,
};

type Error = Box<dyn core::error::Error>;

pub struct RunIdentity<'a> {
    pub project: ProjectId<'a>,
    pub run: ResourceId<'a>,
    pub definition: ResourceId<'a>,
    pub created: Timestamp,
}

pub async fn observe(
    target: RunIdentity<'_>, key: XAuthToken, timeouts: RequestTimeouts,
    monotonic_ms: impl Fn() -> At + Sync,
    mut admit: impl FnMut() -> Result<WallClockTimestamp, Error>,
    mut pause: impl AsyncFnMut(Ticks) -> Result<(), Error>,
) -> Result<JobObservation, Error> {
    let client = ControlClient::asynchronous(
        GetJobRun::route(Locality::Regional(Region::FrPar))?,
        AccountScope::Project(target.project), key, timeouts,
    )?;
    let polling = JobPolling {
        started: monotonic_ms(),
        limits: ActionPollLimits::new(20, Ticks::new(5000), Ticks::new(60_000), Ticks::new(90_000))?,
        backoff: ExponentialBackoff::new(Ticks::new(500), Ticks::new(5000), 2)?,
    };
    let mut watch = GetJobRun::request(target.run.as_str())?.watch(
        &client, Intent::default().sensitive(), target.definition, target.created, polling,
    )?;
    let mut body = vec![0; 524_288];
    let mut headers = [0; 8_192];
    loop {
        match watch.poll_async(&monotonic_ms, admit()?, &mut body, &mut headers).await? {
            JobObservation::Delay(delay) => pause(delay).await?,
            outcome => return Ok(outcome),
        }
    }
}
```

Only `Succeeded` confirms termination with zero exit code. `Unconfirmed`
requires reconciliation. A local timeout or cancellation **never** cancels a
billable job. The transport must also enforce its own deadline. A separate
`Retry-After` on a pending reply stops the waiter and is returned for the
caller to honor; no conversion from wall-clock times to caller ticks is guessed.
Use `poll_blocking` or `poll_local_async` when appropriate. For provider tasks
with other status models see [task and batch workflows](SCALEWAY_WORKFLOWS.md).

## Review a paid change

This example uses `control` and a caller-supplied blocking transport.
It requires a trusted approval callback. It must compare the exact
bytes to the authorized plan, check project, zone, price and desired state,
and return a fresh `Decision::Confirm` with `Approval::BillableMutation` and
a time-limited review context. Return an error to decline. The client must
already be bound to the approved project and official Block v1 route.
It is **not** enough to have permission to list projects or inspect an
Instance that could use the volume.

```rust
use cloud_sdk::{Method, authentication::BlockingAuthenticatedTransport,
    transport::{BoundTransport, DeliveryClassified}};
use cloud_sdk_scaleway::{
    control::{ControlClient, Intent, StorageReview, StorageChange,
        block::v1::api::{CreateVolume, CreateVolumeRequestFromEmpty},
        execute::{Decision, Delivery, PermitClock, PlanStorage, WallClockTimestamp}},
    identity::{Locality, ProjectId, Zone},
};

type Error = Box<dyn core::error::Error>;

pub fn create<'a, T>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, zone: Zone,
    decide: impl FnOnce(Method, &str, Option<&[u8]>) -> Result<Decision<'a>, Error>,
    clock: &impl PermitClock, wall: WallClockTimestamp,
    record_outcome: impl FnOnce(Delivery),
) -> Result<(), Error>
where T: BoundTransport + BlockingAuthenticatedTransport, T::Error: DeliveryClassified + 'static {
    let size = 1_000_000_000;
    let empty = CreateVolumeRequestFromEmpty::object(size)?;
    let selection = CreateVolume::request("archive", project.as_str())?
        .with(CreateVolume::PERF_IOPS, 5000)?.with(CreateVolume::FROM_EMPTY, &empty)?;
    let review = StorageReview::new::<CreateVolume>(
        project, Locality::Zonal(zone), StorageChange::Empty(size))?;
    let prepared = client.prepare(&selection, Intent::default().storage(&review))?;
    let decision = prepared.inspect(decide)??;
    let mut storage = PlanStorage::new();
    let mut reviewed = prepared.review(decision, &mut storage)?;
    let mut once = reviewed.authorize(clock.now())?;
    let outcome = once.execute_blocking(client, clock, wall, &mut vec![0; 524_288], &mut [0; 8192]);
    record_outcome(once.delivery());
    let _response = outcome?;
    // Inspect the typed volume, retain its ID securely and check remote readiness
    // before independently approving any attachment or further charge.
    Ok(())
}
```

Write an operation journal **before** dispatch; the callback above illustrates
delivery reporting, not persistence in the face of process loss. Use
[delivery phases](SCALEWAY_CONTROL_EXECUTION.md) to distinguish preparation
failure from possible execution. Never interpret a decode error or a dropped
future as proof the volume was not created. When delivery is uncertain,
check provider state in the original scope. Record only a conclusive
`Resolution` with `reconcile` on an eligible handle. Reconciliation does
not authorize another attempt. The [Block](SCALEWAY_BLOCK.md) and
[Instance](SCALEWAY_COMPUTE.md) contracts require distinct resource, zone
and effect reviews for every subsequent change.

## Other protocols

- Obtain the correct [credential](SCALEWAY_CREDENTIALS.md) for the service.
  The control token is never a substitute for an S3 signing key, a bearer
  capability or an AI endpoint credential.
- For a serverless deployment, first approve the storage handoff, upload
  the reviewed archive, then independently approve deployment. See
  [Function archives](SCALEWAY_FUNCTION_ARCHIVES.md) and
  [serverless deployment](SCALEWAY_SERVERLESS.md).
- For reports on private networks, IP allocations and Instances, see the
  [cross-service recipes](SCALEWAY_RECIPES.md).
- [Queues](SCALEWAY_QUEUES.md), [Topics](SCALEWAY_TOPICS.md),
  [Registry](SCALEWAY_REGISTRY.md) and [Object Storage](SCALEWAY_STORAGE.md)
  have different wire profiles and permission scopes. An observed name or
  URL does not grant another protocol access.

## Verify the examples

From a checkout with the dependencies cached, run
`python3 scripts/check_scaleway_consumer.py --self-test`. It builds the
README and guide examples as separate blocking and async consumers using
local paths and locked, offline Cargo builds. It never runs those binaries.
The negative checks also verify that stale installation instructions and
an omitted direct `cloud-sdk` dependency fail.
