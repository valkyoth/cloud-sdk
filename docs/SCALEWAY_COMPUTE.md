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
- Check `response.page()` before advancing. v1 header totals come from
  `X-Total-Count`, including the three map catalogs. Private NIC lists use a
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
