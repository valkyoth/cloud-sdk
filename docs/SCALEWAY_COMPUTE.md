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
