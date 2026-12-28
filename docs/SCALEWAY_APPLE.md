# Scaleway Apple silicon

Enable `cloud-sdk-scaleway/control`. This guide covers C41: the 21 operations
in [Apple silicon v1alpha1](https://www.scaleway.com/en/developers/api/apple-silicon/v1alpha1/)
and five in [Private Network v1alpha1](https://www.scaleway.com/en/developers/api/apple-silicon/private-network/v1alpha1/).
Both are pre-GA. Use the versioned `apple_silicon::v1alpha1::api` and
`apple_silicon::v1alpha1::private_network` modules on the
[typed control client](SCALEWAY_CONTROL.md). The checked operation routes
admit `fr-par-3` for management and `fr-par-1` or `fr-par-3` for networking.
Do not switch zones to work around an unavailable operation. There is no
SSH, VNC, network-interface configuration or third-party runner client here.

## Read the current state

Use `GetServerType` (singular `/server-type/{server_type}`), `ListServerTypes`,
`ListOS` and `GetOS` for discovery. A default OS is part of the hardware
offer; an explicit OS requires its own compatible observation. The current
`supported_server_types` list overrides the deprecated `compatible_server_types`.
Fast delivery is a hint, not a guarantee. A nondefault OS can delay delivery.
Never treat an image URL or release-notes URL as authority for another request.

On the public lists only, a missing or empty zone is unavailable metadata.
A nonempty zone must match. A listed default image with an empty support
array must match its offer through the deprecated compatibility list. The
zero-second minimum on listed Asahi offers is not authorization for a
zero-length lease. These exceptions never authorize an installation.

For a small OS catalog use `ListOS::request()?` without a requested page
size, compare the actual count with `total_count`, and keep a byte limit.
This listing can ignore `page_size`. An explicit size remains a hard cap;
the SDK rejects oversized pages instead of truncating or retrying them.

`ListServers`, `ListRunners` and `ListServerPrivateNetworks` require the
bound `project_id`, or an explicit `organization_id` under organization-only
scope. These lists and `ListOS` use `page` starting at 1, `page_size` from
1 through 100 and body `total_count`. Read `reply.page()` and preserve
the same scope and filters under a [bounded traversal](SCALEWAY_PAGINATION.md).
`ListServerTypes` is not paginated. Individual private resources and writes
need a trusted project. Scope checks on returned IDs supplement, but never
replace, IAM or an independent ownership check.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, Operation,
    apple_silicon::v1alpha1::api::{GetServer, ListServers, Server},
};
use cloud_sdk_scaleway::identity::{Locality, Zone};

let project = "11111111-1111-4111-8111-111111111111";
let _route = ListServers::route(Locality::Zonal(Zone::FrPar3))?;
let _page = ListServers::request()?
    .with(ListServers::PROJECT_ID, project)?
    .with(ListServers::PAGE, 1)?
    .with(ListServers::PAGE_SIZE, 10)?;
let _intent = Intent::default().sensitive();

fn ready(reply: &ControlResponse<GetServer>) -> Result<bool, ContractError> {
    let view = reply.data()?;
    Ok(view.get(Server::DELIVERED)?.required()?
        && view.get(Server::STATUS)?.required()?.inspect(|s| s == "ready")?)
}
# Ok::<(), ContractError>(())
```

`GetServer`, server lists and server write results can expose `vnc_url`,
`vnc_port`, `ip`, `ssh_username` and `sudo_password`. Runner data, diagnostics
and local user configuration are also sensitive. Use `Intent::sensitive()`
only for the intended read or change. Observe text through `inspect`; never
log a target, body, access URL, token, password, key or error detail. An
observed string cannot be borrowed past its callback. Drop the checked
response promptly; any copies or application inputs are yours to protect
and clear. The schema supplies no credential expiry. Do not invent a TTL
or cache access details across reinstall, release or address changes.
The VNC authority must match the same result's IPv4 address and supplied
port. A later checked read may report a different address.

## Price and order

Treat each `AppleReview` as single-operation evidence, borrowed by
`Intent::apple`. Choose the exact operation, account, zone and ordered path
parameters (excluding the zone); use `&[]` for collections. A new product
decision replaces the previous one. Obtain fresh independent observations
and approve the actual encoded request with `Prepared::review` separately.

`CreateServer` requires a name, project and hardware type. `BatchCreateServers`
requires project, hardware type and a nonempty array of named machines. The
SDK bounds an order to 100 distinct names and checks the atomic result for
exact membership, distinct IDs, requested hardware and installation. This
is a local safety bound, not a provider quota. Supply the reviewed names
in request order. An ambiguous response is not a reason to submit the batch
again.

The offer is **not a price quote**. Independently obtain hardware and
bandwidth charges per machine for the full authorized interval, in one
currency and decimal scale. `ApplePrice` also takes a total ceiling.
`AppleLease::new` checks quantity, addition and multiplication, minimum
duration, offer speeds and the ceiling. Above-default bandwidth requires
a separate nonzero charge. Orders require an available stock observation.
An omitted public bandwidth selects the offer default. No hidden defaults
are inserted into JSON.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    AppleCommitment, AppleLease, ApplePrice, AppleReview, ControlClient,
    ControlResponse, Intent, apple_silicon::v1alpha1::api::{
        BatchCreateServers, BatchCreateServersRequestBatchInnerCreateServerRequest as Machine,
        GetServerType,
    },
    execute::{Approval, Decision, PermitContext, PermitValidity, PlanStorage, RemoteState},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};
use cloud_sdk_scaleway::wire::scalar::Duration;

// No network call. Supply a checked offer, independent pricing, confirmed
// prerequisites and a short-lived review identity from your application.
fn review_batch<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, offer: &ControlResponse<GetServerType>,
    price: ApplePrice, context: PermitContext<'_>, validity: PermitValidity, remote: RemoteState,
) -> Result<(), Box<dyn core::error::Error>> {
    let lease = AppleLease::new(
        offer, AppleCommitment::Day, Duration::new(86_400, 0)?, 1_000_000_000, 2, price,
    )?;
    let evidence = AppleReview::for_operation::<BatchCreateServers>(
        AccountScope::Project(project), Zone::FrPar3, &[],
    ).names(&["build-a", "build-b"]).lease(lease);
    let first = Machine::object()?.with(Machine::NAME, "build-a")?;
    let second = Machine::object()?.with(Machine::NAME, "build-b")?;
    let machines = [&first, &second];
    let request = BatchCreateServers::request(project.as_str(), "M2-M", &machines)?;
    let prepared = client.prepare(&request, Intent::default().sensitive().apple(&evidence))?;
    let decision = Decision::Confirm {
        approval: Approval::BillableMutation(lease.cost()), remote, context, validity,
    };
    let mut storage = PlanStorage::new();
    let _reviewed = prepared.review(decision, &mut storage)?;
    Ok(())
}
```

The client account in this example is project-only. For a combined
organization and project, select that exact scope for the review.
Use `Approval::BillableMutation(lease.cost())` for either order and
`Approval::BillableDestructive(lease.cost())` for **every** `UpdateServer`,
including rename, cancellation or scheduling. The exact currency, scale,
expected cost and maximum must match. These checks are local: no price,
spending cap or termination timer is transmitted to Scaleway.

- `AppleCommitment::Day` corresponds to the default `duration_24h`. The
  minimum allocation is at least 24 hours, even for `none`. A longer offer
  minimum wins. A returned `deletable_at` must fit the independently reviewed
  lock window from creation (or from the observed update time).
- `RenewedMonthly` explicitly accepts recurring charges. Quote the entire
  billing period and choose a suitable maximum lock window; a billing month
  is not assumed to be a fixed number of days. This does **not** cap lifetime
  spend or automatically cancel renewal.
- Updates use a nested `CommitmentTypeValue`, not the flat create string.
  Use `{"commitment_type":{"commitment_type":"none"}}` with `NoRenewal` to
  cancel an observed renewal. Independently re-read the cancellation state
  and effective dates. Cancellation is neither deletion nor a refund.
- Supply a fresh `GetServer` via `server` and independent UTC `observed_at`
  for updates and releases. An empty PATCH or an undocumented null reset is
  refused. Acknowledge `ScheduleDeletion` or `CancelDeletion` before the
  deletion time. Cancel renewal and read back its effect before scheduling
  deletion. `EnableVpc` and `DisableVpc` change network support; check
  the resulting status and addresses before depending on connectivity.
  `DeleteServer` also requires `offer`, `Release`, no active monthly renewal
  and both elapsed time constraints. A successful DELETE returns 204.

## Restart, reinstall and diagnostics

Use a fresh `GetServer` that includes creation and deletion times,
bandwidth and commitment. Neither action authorizes a change of billing
terms. Select `Reboot` for `RebootServer`. `ReinstallServer` requires a matching
offer and `Erase`: **all disk data and configuration will be lost**.
Omitting `os_id` deliberately selects the offer default. Providing it
requires `image` with the requested ID, zone and hardware support. Separately
acknowledge `BetaImage` and `KernelExtensions` when applicable, including
beta defaults. Fetch new state before relying on access credentials.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    AppleEffect, AppleReview, ContractError, ControlClient, ControlResponse, Intent,
    apple_silicon::v1alpha1::api::{GetOS, GetServer, GetServerType, ReinstallServer},
};
use cloud_sdk_scaleway::identity::{AccountScope, Zone};

fn prepare_reinstall<T: BoundTransport>(
    client: &ControlClient<'_, T>, scope: AccountScope<'_>, server_id: &str,
    server: &ControlResponse<GetServer>, offer: &ControlResponse<GetServerType>,
    os_id: &str, image: &ControlResponse<GetOS>,
) -> Result<(), ContractError> {
    let path = [server_id];
    let evidence = AppleReview::for_operation::<ReinstallServer>(scope, Zone::FrPar3, &path)
        .server(server).offer(offer).image(image).effects(&[AppleEffect::Erase]);
    let request = ReinstallServer::request(server_id)?.with(ReinstallServer::OS_ID, os_id)?;
    let _prepared = client.prepare(&request, Intent::default().sensitive().apple(&evidence))?;
    Ok(())
}
```

`StartConnectivityDiagnostic` uses a reviewed server and a body `server_id`.
`GetConnectivityDiagnostic` takes the returned diagnostic ID. A healthy
result must be complete. Supported actions in a diagnostic do not authorize
a reboot or reinstall. Use a fresh review for any follow-up action.

## Private Networks

Use `ListServerPrivateNetworks` and `GetServerPrivateNetwork` before a
change. The former sends repeated `ipam_ip_ids` query keys. Supply the entire
current set of network IDs via `networks`. An empty set asserts that none are
attached. Bind each target network and intended IPAM IDs through `addresses`.
`AddServerPrivateNetwork` requires a new membership. A missing address list
also requires `AutomaticAddress`; an add result can lack IPAM IDs.
`DeleteServerPrivateNetwork` binds the existing server and network IDs,
in that order. Successful removal returns 204.

`SetServerPrivateNetworks` replaces the **whole set**, including removal of
omitted attachments. Explicitly approve `ReplaceNetworks`. An empty list
as a map value means next available address and requires `AutomaticAddress`;
null has no such meaning. Use distinct networks (at most eight per server),
VLANs and IPAM IDs. Verify final attachment, VLAN and address observations.
The service documents manual VLAN configuration and 1 Gbps private bandwidth.
This SDK does not configure the host.

```rust
use cloud_sdk_scaleway::control::{
    AppleEffect, AppleReview, Intent, apple_silicon::v1alpha1::private_network::SetServerPrivateNetworks,
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};

let account = AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?);
let server = "33333333-3333-4333-8333-333333333333";
let network = "88888888-8888-4888-8888-888888888888";
let path = [server];
let current = [network];
let allocation = [(network, &[][..])];
let evidence = AppleReview::for_operation::<SetServerPrivateNetworks>(
    account, Zone::FrPar1, &path,
).networks(&current).addresses(&allocation)
 .effects(&[AppleEffect::ReplaceNetworks, AppleEffect::AutomaticAddress]);
let _intent = Intent::default().apple(&evidence);
let mappings = [(network, Some(&[][..]))];
let _request = SetServerPrivateNetworks::request(server, &mappings)?;
# Ok::<(), Box<dyn core::error::Error>>(())
```

## Runners and sensitive configuration

`GetRunner` and `ListRunners` return runner IDs, zones and status, but no
project ownership field. Verify the trusted inventory independently.
`CreateRunner` and `UpdateRunner` require the selected provider and exactly
one matching GitHub or GitLab configuration. Supply a reviewed HTTPS target
via `runner_destination`, never an embedded credential or URL query. A token
belongs only in the protected request field, not the review or permit context.
The provider need not echo it. This SDK sends a management request to
Scaleway, never a request to the runner destination.

`UpdateRunner` and `DeleteRunner` require an independent `runner` observation
and `ReplaceRunners`. Successful deletion returns 204. Apply a reviewed
`runners` set to a server by ID; replacement can remove omitted runners and
also needs `ReplaceRunners`. The older inline configuration on server creation
is an alternative, not a supplement, and `DownloadRunner` explicitly approves
installation when requested. Runner ID sets and labels are bounded to 128.

`GetUserConfiguration` and `UpdateRunnerConfigurationStatus` have no server
ID parameter or ownership fields in their results. Do not invent a path or
treat a selected client scope as proof of which machine is local. Independently
establish the local context before acknowledging `LocalConfiguration` and
`sensitive()`. Do not log returned SSH keys, VNC password or runner settings.
Bind status report keys via `runners`; sanitize any error strings before
submission. The expected status response is an empty JSON object, not 204.

## Dispatch and recovery

For a prepared change, approve the exact risk, cost and independently
verified preconditions under a bounded permit. Authorize one attempt and
use `execute_blocking`, `execute_async` or `execute_local_async`. A response
can be transitional or report an error state. Re-read before relying on
delivery, installation, network status or release. No action is polled or
retried automatically.

Keep the dispatch handle through cancellation. Even an unpolled reserved
future may be classified as possibly sent. Reconcile uncertain delivery with
independent observations through the [workflow](SCALEWAY_WORKFLOWS.md).
A malformed 200 or an unexpected machine, image, price term, address or batch
member is a decode failure **after** delivery, not proof nothing changed.
Check resources and billing before making a new decision. Never replay an
uncertain create, reinstall, renewal or network replacement blindly.

Offline fixtures in `control::api::tests::apple` cover all 26 contract IDs
in all three modes using synthetic data, not live service observations.
