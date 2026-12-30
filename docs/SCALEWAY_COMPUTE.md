# Scaleway Compute

Enable `cloud-sdk-scaleway/control`. Use the existing [typed control client](SCALEWAY_CONTROL.md)
with a trusted account and explicit zone. Routes are on `api.scaleway.com`.
Neither the document default nor the client's current zone can upgrade, downgrade
or redirect a request. No ambient credentials, implicit follow-up requests or SDK
network calls are involved in the examples.

## C18: Instance inventory

[Instance v1](https://www.scaleway.com/en/developers/api/instance/v1/) and
[Instance v2alpha1](https://www.scaleway.com/en/developers/api/instance/v2alpha1/)
are **different contracts**. The former uses wrappers such as `{"server":...}`,
per-page numbers, underscore paths and CSV selectors. The latter returns
resources directly and uses page tokens, hyphenated paths and repeated keys.
Its snapshot and volume operations are in `v2alpha1::volume`, not `api`.
Use the response type selected by the operation, never a shape inferred from JSON.

```rust
use cloud_sdk_scaleway::control::{ContractError, Operation, instance::v1::api::ListServers};
use cloud_sdk_scaleway::identity::{Locality, Zone};

let project = "11111111-1111-4111-8111-111111111111";
let _route = ListServers::route(Locality::Zonal(Zone::FrPar1))?;
let request = ListServers::request()?
    .with(ListServers::PROJECT, project)?
    .with(ListServers::TAGS, &["env:dev", "worker"])?
    .with(ListServers::PAGE, 1)?
    .with(ListServers::PER_PAGE, 20)?;
assert_eq!(format!("{request:?}"), "Record([redacted])");
# Ok::<(), ContractError>(())
```

- A project-scoped v1 inventory request includes `project`. For an explicit
  organization-wide inventory use organization-only scope with `organization`.
  Unscoped image discovery requires `public=true`; unscoped image retrieval
  accepts only a public image. The hardware catalogs and default security
  rules have no project selector. Dedicated Pools need a trusted organization.
  Private resource reads require project scope. Where the API returns no
  ownership evidence (for example user data), independently confirm ownership
  before reading; local scope is not a substitute for server IAM.
- v1 CSV filters take **separate** values without embedded commas. This applies
  to tags on IPs, placement and security groups, servers, private NICs and
  volumes, and to server IDs and Private Networks on `ListServers`. Image
  and snapshot tags remain scalar. A flexible IP selector accepts an ID
  or a single address. CIDR prefixes, family, network membership, MAC spelling
  and port range order are checked where present. Use canonical UUIDs, not URLs.
  Supply network-aligned CIDRs for outgoing security group rules. The SDK
  rejects nonzero host bits instead of silently expanding the requested range.
- Both v1 `ListServersTypes` and v2alpha1 `ListServerTypes` can return
  `gpu_info: null`. Use `Presence` to distinguish this from a missing
  member or typed hardware details. Do not infer GPU capacity from null.
- Check `response.page()` before advancing. v1 header totals come from
  `X-Total-Count`, including the three map catalogs. Only `ListServersTypes`
  and `ListVolumesTypes` discard an advisory `Link` header. They never
  navigate it or accept a `Location`. Private NIC lists use a
  JSON total. Alpha pages use `total_count` with a nullable `next_page_token`;
  a total does not encode the next cursor. Do not retain cursors across changes
  of scope, version or filter. Follow [pagination limits](SCALEWAY_PAGINATION.md)
  with at most 100 records per request. Supply a bounded page/byte budget.
- Use `Intent::default().sensitive()` only for a separately reviewed sensitive
  operation, including v1 server lists and user-data keys. v1 `GetServerUserData`
  is raw, not a JSON File envelope. The alpha server and template endpoints
  return JSON `UserData`. Use `GetServerCloudInit` or `GetTemplateCloudInit`
  for `cloud-init`; the other key operations cannot alias these reads.
  Alpha content is checked Base64, observable as protected text. Do not log
  the key, body, request target, returned text or any copied content.
- Missing and null are distinct. Explicit null requires a nullable schema.
  Unknown output fields or enum spellings cannot select operations, replace an
  ID, imply task completion or grant authority. Validate the desired resource
  state independently. Public catalogs and prices are observations, not quotes.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, instance::v2alpha1::api::{GetUserData, UserData},
};

let server = "33333333-3333-4333-8333-333333333333";
let _request = GetUserData::request(server, "boot")?;
let _intent = Intent::default().sensitive();
fn has_content(reply: &ControlResponse<GetUserData>) -> Result<bool, ContractError> {
    reply.data()?.get(UserData::CONTENT)?.required()?.inspect(|s| !s.is_empty())
}
# Ok::<(), ContractError>(())
```

The offline tests under `control::api::tests::compute` exercise the documented
request bytes and status in blocking, Send async and local async modes. The v1
raw-media pair is handled by the shared control transport and its fixtures.

The [source mapping](SCALEWAY_SUPPLEMENT_TYPES.md) distinguishes v1 bytes
from the alpha JSON fields. A successful v1 user-data GET can be empty, or
contain arbitrary bytes. Its `data()` view is unavailable; use a scoped
callback. Caller-owned copies must be protected and cleared independently.

```rust
use cloud_sdk_scaleway::control::{ContractError, ControlResponse, instance::v1::api::GetServerUserData};

fn inspect(reply: &ControlResponse<GetServerUserData>) -> Result<bool, ContractError> {
    reply.with_user_data(|bytes| bytes.starts_with(b"#cloud-config"))
}
```
None of this is live-service verification.

## C19: Instance v1 changes

`ComputeIntent::for_operation` identifies **one** independently reviewed
operation, account, zone and ordered path arguments (excluding the zone).
A collection takes `&[]`. Use the same trusted account as the control client.
Obtain evidence from a fresh observation, not by accepting request values as
approval. `Intent::compute` borrows the review during preparation. The v1 raw
`SetServerUserData` request additionally requires `sensitive()` and
`ComputeEffect::Replace`, including an explicit empty replacement. Bind the
server and key in that order. The PATCH body is the original `text/plain`
bytes, not a JSON File or a Base64 string. Clear your own buffer after use.

```rust
use cloud_sdk_scaleway::control::{ComputeIntent, Intent, instance::v1::api::{
    CreateServer, VolumeServerTemplate,
}};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let account = AccountScope::Project(project);
let review = ComputeIntent::for_operation::<CreateServer>(account, Zone::FrPar1, &[]);
let _intent = Intent::default().sensitive().compute(&review);
let root = VolumeServerTemplate::object()?
    .with(VolumeServerTemplate::VOLUME_TYPE, "l_ssd")?
    .with(VolumeServerTemplate::SIZE, 300_000_000_000)?;
let volumes = [("0", &root)];
let _create = CreateServer::request("my-new-instance", "GP1-S")?
    .with(CreateServer::PROJECT, project.as_str())?
    .with(CreateServer::IMAGE, "ubuntu_noble")?
    .with(CreateServer::VOLUMES, &volumes)?;
# Ok::<(), Box<dyn core::error::Error>>(())
```

```rust
use cloud_sdk_scaleway::control::{ComputeIntent, Intent, ServerPower, instance::v1::api::ServerAction};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let account = AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?);
let server = "33333333-3333-4333-8333-333333333333";
let target = [server];
let review = ComputeIntent::for_operation::<ServerAction>(account, Zone::FrPar1, &target)
    .server(ServerPower::Stopped, false, false)
    .action("poweron");
let _intent = Intent::default().compute(&review);
let _start = ServerAction::request(server, "poweron")?;
# Ok::<(), Box<dyn core::error::Error>>(())
```

- Call `prepare`, inspect the exact wire privately, then `review` with the
  specific C13 risk, current observed preconditions and bounded cost approval
  where applicable. These are separate from product decisions. Include a
  review identifier for your evidence in `PermitContext`. Authorize once.
  No automatic image selection by this SDK, price lookup, cleanup or retry.
  Labels can select the marketplace's latest image. Check OS, SSH key,
  disk and address defaults, local storage constraints and quotas yourself.
- Explicit names replace SDK-generated random names. Specify the project
  for project-scoped creates; organization-only creates can select that
  organization's default project. Project ownership is never inferred from
  a nested reference. Treat actions on related resources as separate IAM checks.
- PATCH omission preserves a field. Nullable clears require `Replace`;
  a full PUT also requires `Replace`. Read existing fields before replacing
  them. Empty arrays differ from omission. Update an administrator key with
  the documented empty string only after `RemoveProtection`. Resizing requires
  `Resize`, a stopped server outside placement or the observed disk size.
  Volume sizes must be positive multiples of 512 bytes and cannot shrink.
  Existing disk IDs cannot be mixed with creation parameters; check boot
  choices and use contiguous numeric slots starting at zero.
- Confirm the current attachment with `attachment`: `None` is affirmative
  evidence of detachment. Releasing an IP to IPAM does not release the IPAM
  reservation. IP movement needs `Move`. Deleting a stopped unprotected
  server differs from `terminate`, which requires `Cascade` and can destroy
  local SSD and scratch volumes. Backups exclude scratch storage; only
  `backup` can select a backup name or per-volume options. `RoutedIp` admits
  the one-way migration, not reversal. v1 may omit pending or failed NICs.
- Security changes need `NetworkPolicy`, even deletion of a deny rule.
  Preserve the SMTP setting via `default_security` on PUT. A rule PATCH
  uses port zero for clearing. Use uppercase protocols here, distinct
  positions for multiple replacements and no ports on ICMP/ANY. Omitted
  rules are deleted on replacement. Exact replies do not eliminate races.
- Use `Publish` for public images. For snapshot import and export use
  `object` to confirm the same-region bucket and exact key independently.
  No returned URI is fetched. Legacy block plan/apply additionally require
  `experimental`, `sensitive` and `LegacyMigration`. Plan one source, review
  every affected disk, and pass the checked result through `migration`.
  Use protected inspection for the validation key; do not log or persist it.
  These SDK-only compatibility operations are not general Block Storage APIs.
- A checked task, or a successful HTTP status, need not mean completion.
  Inspect status and item results. A malformed response can follow a real
  mutation. Keep the dispatch handle through cancellation. Reconcile against
  fresh, scoped resource reads and [delivery policy](SCALEWAY_CONTROL_EXECUTION.md).
  Never replay an entire uncertain or partially applied replacement. Do not
  poll task links, silently select another version or retry on transport loss.

## C20: alternate Instance actions

On the v2alpha1 server and template create/update requests, set
`CDROM_OPTION` to `"enabled"`, `"disabled"` or `"default"` to control the
virtual CD-ROM that can expose cloud-init or user data to the guest.
Omitting the field leaves the decision to Scaleway on creation and avoids
requesting a change on update. The SDK never inserts the schema's
`unknown_cdrom_option` sentinel. Inspect `Server::CDROM_OPTION` or
`Template::CDROM_OPTION` on the reply; an absent field is not a disabled drive.

Stay on the selected track. A v1 operation and an alpha operation with the
same short name have unrelated IDs. To migrate, read and reconcile the
old resources, verify the target product's availability, then rebuild the
request and all approvals from the target contract. Do not retry an uncertain
v1 write with an alpha call. In particular:

| v1 | v2alpha1 |
| --- | --- |
| `commercial_type`, indexed volume map, top-level image | `server_type`, volume list, image on each new disk |
| `ServerAction`, then task evidence | Explicit start, stop, pause, reboot or stop-and-delete; observe the returned server |
| `sbs_volume` and v1 disk types | `sbs` on server/templated disks; `volume::CreateVolume` accepts local SSD or scratch, not SBS |
| `stateful` and `enable_default_security` | `stateless` and `disable_default_rules`, both reversed in meaning |
| Uppercase rule protocol, destination port scalars | Lowercase protocol, separate source/destination ranges, one-based positions |
| Raw server user data | JSON containing one Base64 encoding of the supplied bytes |

For v2alpha1 rule additions and replacements, each submitted rule must
match a distinct returned rule, including address filters, port bounds and
any explicit position. Both Instance versions compare supplied CIDRs by
address family, network and prefix, not IPv6 spelling. In v2alpha1 an
omitted filter on a new rule can be returned as an explicit all-addresses
range (`0.0.0.0/0` or `::/0`) of the matching family. PATCH omission leaves
the field unchecked; an explicit null requires a cleared filter (absent,
null or all addresses). A supplied range must still be echoed, even for
an explicit /0. Reconcile a mismatch before retrying.

When a private interface uses a security group, confirm that the group
is stateful (`stateless = false` on v2alpha1) before approving the network
policy. A group ID alone cannot establish that fact. The provider also
filters traffic between Instances on the same Private Network; see
[Scaleway's connectivity guidance](https://github.com/scaleway/docs-content/blob/87dcf1a167d811bacd52a6585a6e18d4735a3ba8/pages/ipam/reference-content/public-connectivity-best-practices.mdx).

Use an organization for Dedicated Pools. Other changes need a trusted project.
Server names use ASCII letters, numbers, spaces, dots and hyphens. Choose
an existing volume ID or a new configuration per entry. A new disk needs
a name, positive sector-aligned byte size or source, and an explicit type.
Only SBS can select performance IOPS. Scratch does not restore an image
or snapshot. Booking an IP and attaching a reserved IP are separate choices.
Review the security impact of public interfaces and template networks with
`NetworkPolicy`. A move-enabled attach additionally requires `Move` and the
previous server. Choosing a boot disk requires `Replace` and a stopped server.

- Use `server` to supply a fresh power and protection observation. Start a
  stopped or paused server; pause a running server. Reboot or stop a running
  or paused server. `StartSpotServer` is a separate, experimental SDK operation.
  Deleting a stopped unprotected server has **query** selectors; stopping
  and deleting a running or paused server takes **JSON** selectors instead.
  Approve `Cascade` and review any omitted defaults, including the inverted
  `keep_all_private_nics` flag. A list and its corresponding bulk switch
  cannot coexist. Selection is not evidence that an attachment still exists.
- `DeleteSecurityGroupRules` carries a JSON list of rule IDs and
  `DeleteTemplate` carries `{}`. Empty success and an empty request are
  different. Require `NetworkPolicy` even for removal of a deny rule. Check
  resulting members and precedence after changes. Partial results, even on
  HTTP success, need reconciliation before planning anything else.
- The alpha snapshot API uses `object_key`, not the v1 `key`. Bind the
  separately authorized bucket, region and key with `object`. Review a
  public snapshot with `Publish`. Use fresh sector-aligned size evidence for
  volume growth and verify detachment before deleting a volume.
- Templates record future configuration. Replacing lists uses the
  `update_volumes` / `update_private_networks` wrappers. The local safety
  bound on requested template public IPs is 512 combined, not a quota.
  Reducing a template does not update previously created servers.
  Guard the template, RDP key, boot data and log messages as sensitive.
  Use `Replace` on PUT. Write nonempty bytes; use a delete for removal.
  Do not convert a Base64 reply back to bytes by logging it or passing it
  to a general-purpose serializer. The caller owns its original buffers.

```rust
use cloud_sdk_scaleway::control::{
    ComputeEffect, ComputeIntent, Intent,
    instance::v2alpha1::api::{CreateTemplate, CreateTemplateRequestVolumeTemplateInput as Disk},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let root = Disk::object()?
    .with(Disk::NAME, "boot volume")?
    .with(Disk::VOLUME_TYPE, "sbs")?
    .with(Disk::IMAGE_LABEL, "ubuntu_noble")?;
let disks = [&root];
let request = CreateTemplate::request(project.as_str(), "workers", "PLAY2-NANO", 1, 0)?
    .with(CreateTemplate::VOLUMES, &disks)?;
let review = ComputeIntent::for_operation::<CreateTemplate>(
    AccountScope::Project(project), Zone::FrPar1, &[],
).effects(&[ComputeEffect::NetworkPolicy]);
let _intent = Intent::default().sensitive().compute(&review);
assert_eq!(format!("{request:?}"), "Record([redacted])");
# Ok::<(), Box<dyn core::error::Error>>(())
```

## Autoscaling v1alpha2

The pinned [Autoscaling API](https://www.scaleway.com/en/developers/api/autoscaling/v1alpha2/)
describes a **private beta**. Its availability table lists only `fr-par-1`,
`fr-par-2` and `fr-par-3`. Preparation uses this narrower set even where an
operation's generic zone enum is broader. It is not the Instance service.
Check eligibility and the template, network and quotas before making changes.
`ManagedScaling` acknowledges the managed IAM application, Cockpit metrics
access and autonomous resource creation. This SDK does not obtain credentials
for these services.

```rust
use cloud_sdk::operation::CurrencyCode;
use cloud_sdk_scaleway::control::{
    ComputeEffect, ComputeIntent, Intent,
    autoscaling::v1alpha2::api::{
        CreateGroup, GroupScalingPolicyScalingPolicyCpuTarget as Cpu, ScalingPolicySpec as Policy,
    },
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let template = "44444444-4444-4444-8444-444444444444";
let cpu = Cpu::object()?.with(Cpu::TARGET_AVG_PERCENT, 30)?;
let policy = Policy::object()?
    .with(Policy::MINIMUM_SIZE, 2)?
    .with(Policy::MAXIMUM_SIZE, 8)?
    .with(Policy::SCALE_OUT_COOLDOWN, "2.5s")?
    .with(Policy::CPU_TARGET, &cpu)?;
let _request = CreateGroup::request(project.as_str(), "workers", template, &policy)?;
let review = ComputeIntent::for_operation::<CreateGroup>(
    AccountScope::Project(project), Zone::FrPar1, &[],
).effects(&[ComputeEffect::ManagedScaling]).capacity(template, 8);
let _intent = Intent::default().compute(&review);
// Illustrative units only. Independently price the full billing interval.
let _cost = review.capacity_cost(CurrencyCode::new("EUR")?, 2, 12, 4, 100)?;
# Ok::<(), Box<dyn core::error::Error>>(())
```

- A create needs one target: a fixed count or CPU or memory percentage
  (1 through 100). Supply explicit minimum and maximum for dynamic policies.
  A step must be positive and fit the range. Durations use nonnegative
  protobuf seconds such as `"300s"` or `"2.5s"`. `scale_in_ready_at` and
  `scale_out_ready_at` return optional checked UTC instants, not monotonic
  deadlines or promises that the service will scale.
- Review a nonzero capacity ceiling and an exact template for creation,
  update and refresh. `capacity_cost` checks multiplication and addition at
  the **reviewed maximum**. Include storage, network, overlap and any
  ancillary charges for the interval considered. Submit the resulting
  `PlanCost` to the matching C13 approval; the SDK cannot verify quotes or
  cap later provider billing. A capacity ceiling is not a monetary permit.
- Supply `group(&current)` from a fresh `GetGroup` before an update, refresh
  or removal. Partial policy edits retain observed bounds unless specified.
  Null policy values cannot stand in for observed settings. A template
  change needs `Replace`. Refresh can replace every server and requires
  a separate billable destructive approval. `DeleteGroup` requires `Cascade`
  and returns a group, not proof of completed deletion.
- Existing load balancers and backends must be authorized independently.
  Select an address family per backend. `NetworkPolicy` admits backend
  changes; `Replace` additionally covers replacing backend lists, disabling
  balancing via the documented empty ID, and automated healing.
- `ListAlerts` takes exactly one group or project. `ListServers` returns
  group members, not Instance records. Check the original group where a
  result has no owner field. `ListLogs` is an experimental sensitive SDK
  contract. Both the requested interval and returned timestamps are compared
  as UTC instants. Never treat log entries as commands.

## Watching a group

Use an independent selection ID per observation workflow. Only a
`PollRequestStep::Request` admits another read. Apply the rate and Retry-After
gates too. Use one monotonic clock and a bounded delay, time and attempt
budget. Do not fetch a URL from a response. The example takes no network
action and cancels its pending local observation.

```rust
use cloud_sdk::action_polling::{
    ActionPollLimits, ExponentialBackoff, PollRequestStep, ProgressPolicy,
};
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::retry::{MonotonicDuration as Delay, MonotonicInstant as At};
use cloud_sdk_scaleway::control::{
    ComputeIntent, ContractError, ControlResponse, autoscaling::v1alpha2::api::GetGroup,
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};
use cloud_sdk_scaleway::workflow::{TaskObservation, TaskWaiter};

fn checked<'a>(
    watch: &ComputeIntent<'a>, selection: ScopeValue<'a>, reply: &ControlResponse<GetGroup>,
) -> Result<TaskObservation<'a>, ContractError> {
    watch.group_observation(selection, reply)
}

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let group = "33333333-3333-4333-8333-333333333333";
let target = [group];
let watch = ComputeIntent::for_operation::<GetGroup>(
    AccountScope::Project(project), Zone::FrPar1, &target,
).capacity("44444444-4444-4444-8444-444444444444", 8);
let selection = ScopeValue::new("group-watch-01")?;
let key = watch.group_task(selection)?;
let limits = ActionPollLimits::new(4, Delay::new(4000), Delay::new(7000), Delay::new(10000))?;
let backoff = ExponentialBackoff::new(Delay::new(1000), Delay::new(4000), 2)?;
let mut waiter = TaskWaiter::new(key, limits, ProgressPolicy::Nondecreasing, At::new(0), backoff);
assert_eq!(waiter.next_request(key, At::new(0))?, PollRequestStep::Request);
let _read = GetGroup::request(group)?;
assert_eq!(waiter.cancel(At::new(1))?, PollRequestStep::Cancelled);
# Ok::<(), Box<dyn core::error::Error>>(())
```

Pass `checked`'s result to `waiter.observe` for a real poll. Cancel on contract
errors. Local cancellation never cancels remote work. Only a matching active
group at its target size with explicitly empty open alerts indicates observed
convergence. Even that cannot prove a particular rollout completed or an
uncertain request was applied. Reconcile resource identities and revisions
independently before resolving an outstanding dispatch.
