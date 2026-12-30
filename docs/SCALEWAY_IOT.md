# Scaleway IoT Hub (C58)

Enable `cloud-sdk-scaleway/control`. This uses `alloc` without requiring a
standard library or native client runtime. Import the generated operations
from `control::iot::v1::api` and the independent review types from
`control::iot_review`.

## Reviewed scope

The [December inventory](../provider-drift/scaleway/inventory.json) (build
`v1.9523.0`) and [control ledger](../provider-drift/scaleway/contracts.jsonl)
assign exactly 36 IoT Hub v1 requests to C58, under
`https://api.scaleway.com/iot/v1/regions/fr-par`. The pinned
[public schema](https://www.scaleway.com/en/developers/api/iot/v1/schema.yml)
has SHA-256 `2debca27ad3b65022bd2b2799e1d2e1abb2ccef4125089624db5fe576a0e1432`.
The pinned [Go model](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/iot/v1/iot_sdk.go)
supplements types such as filter arrays and twin maps; no external SDK sends requests.

- 9 hub and authority operations, 10 device and certificate operations.
- 4 network operations, 5 export route operations, 2 metric reads.
- 6 beta Cloud Twin document operations. There is no separate event feed
  operation; event controls are on the hub.

[MQTT, WebSocket, REST and Sigfox networks](https://www.scaleway.com/en/docs/iot-hub/reference-content/networks/)
are **not** control endpoints. This SDK manages the resources but never
connects a device, subscribes, publishes, invokes a webhook or executes a
query. In particular, publishing via a [REST network](https://www.scaleway.com/en/docs/iot-hub/how-to/setup-use-rest-network/)
uses a different destination, audience and secret. It is not a 37th
control operation. Never forward `X-Auth-Token` to those destinations.

## Prepare a request

Start with independently verified project and hub IDs. Include an
organization when known. A `Review` covers one operation, account, region,
parent and action. Pass `None` for the hub only on ListHubs and CreateHub.
Use `Credentials::None` unless a **separate** credential decision applies.
The empty review grants nothing. `Intent::iot` replaces any product approval.
Every operation requires `sensitive()`, including empty replies: device IDs
can function as login names, and device, hub, topic and document names
can identify equipment or people. Do not log paths, filters, bodies or results.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ContractError, ControlClient, Intent, iot::v1::api::ListDevices,
    iot_review::{Action, Credentials, Review},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region, ResourceId};

fn prepare_list<T: BoundTransport>(
    client: &ControlClient<'_, T>, account: AccountScope<'_>, hub: ResourceId<'_>,
) -> Result<(), ContractError> {
    let review = Review::new::<ListDevices>(
        account, Region::FrPar, Some(hub), Action::InspectHub, Credentials::None,
    );
    let request = ListDevices::request()?
        .with(ListDevices::HUB_ID, hub.as_str())?
        .with(ListDevices::PAGE, 1)?
        .with(ListDevices::PAGE_SIZE, 25)?;
    let intent = Intent::default().sensitive().iot(&review);
    let _prepared = client.prepare(&request, intent)?;
    Ok(())
}
```

Use `Action::Hubs` and matching `project_id` on ListHubs. ListDevices,
ListRoutes and ListNetworks require the reviewed `hub_id`. Page numbers
start at 1; page size is 1 to 100. Keep filters fixed and use
[bounded traversal](SCALEWAY_PAGINATION.md) with `response.page()`.
ListTwinDocuments is unpaginated and locally limited to 512 entries.

Use the [control client](SCALEWAY_CONTROL.md) and its three execution modes.
Inspect the exact request privately; provide the independent cost,
destructive and [remote-state decision](SCALEWAY_WORKFLOWS.md) before
authorizing a one-use dispatch. Recheck permissions, counts, quotas, price
and dependencies. A checked response view is evidence, not proof of
freshness. IAM is enforced remotely. Some child operations carry only the
child ID; verify parent ownership separately. SRNs use the `iot-hub` slug.

## Hubs and events

- `CreateHub` takes a reviewed `HubSettings`. Check the price of
  `plan_shared`, `plan_dedicated` or `plan_ha`. New hubs use managed trust.
  The event prefix defaults to `$SCW/events`. Changing event disclosure or
  renaming a hub can affect subscribers and name-based access policies.
- Use `InspectHub` for GetHub. `ChangeHub` checks the final settings against
  the PATCH and the previous stable hub. Omitted fields retain their value.
  Graphite configuration is marked unimplemented in the schema and cannot
  be enabled through this SDK. Event prefixes cannot contain wildcards.
- `PowerHub` requires a stable opposite state. Re-read until `ready` and
  enabled, or `disabled` and not enabled, using a bounded deadline. Error,
  transition and unknown states do not prove completion. Returned broker
  names must match [the Paris endpoint](https://www.scaleway.com/en/docs/iot-hub/api-cli/getting-started-with-iot-hub-api/);
  this is not broker authentication.
- `DestroyHub` with `devices: false` requires zero devices. For a deliberate
  cascade set both `devices: true` and `DeleteHub::DELETE_DEVICES` to true.
  Inventory routes, integrations, data and clients before removal.
- GetHubCA uses `InspectHub` and `InspectAuthority`. SetHubCA uses
  `InstallAuthority` and `ReplaceAuthority`. Verify the approved CA, signed
  challenge and common name equal to the hub ID outside the SDK. Turn off
  provisioning first. After checking the new trust chain, only a custom-CA
  hub may enable auto-provisioning. A new trusted name can then enroll a
  device and incur costs.

## Devices and keys

`CreateDevice` requires explicit connection flags and both filter rules.
The following preparation uses a checked ready hub, mutually authenticated
connections, a single login, limited publishing and no subscriptions.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ContractError, ControlClient, ControlResponse, Intent, iot::v1::api::*,
    iot_review::{Action, Credentials, DevicePolicy, Filters, Review},
};
use cloud_sdk_scaleway::identity::{AccountScope, Region, ResourceId};

fn register<T: BoundTransport>(
    client: &ControlClient<'_, T>, scope: AccountScope<'_>,
    hub_id: ResourceId<'_>, checked: &ControlResponse<GetHub>,
) -> Result<(), ContractError> {
    let topics = ["meters/17/temperature"];
    let policy = DevicePolicy {
        allow_insecure: false, multiple: false, templates: false,
        publish: Filters::Accept(&topics), subscribe: Filters::Accept(&[]),
    };
    let hub = checked.data()?;
    let review = Review::new::<CreateDevice>(
        scope, Region::FrPar, Some(hub_id),
        Action::CreateDevice { hub: &hub, name: "meter", policy: &policy },
        Credentials::IssueDevice,
    );
    let publish = DeviceMessageFiltersRuleInput::object()?
        .with(DeviceMessageFiltersRuleInput::POLICY, "accept")?
        .with(DeviceMessageFiltersRuleInput::TOPICS, &topics)?;
    let subscribe = DeviceMessageFiltersRuleInput::object()?
        .with(DeviceMessageFiltersRuleInput::POLICY, "accept")?
        .with(DeviceMessageFiltersRuleInput::TOPICS, &[])?;
    let filters = DeviceMessageFiltersInput::object()?
        .with(DeviceMessageFiltersInput::PUBLISH, &publish)?
        .with(DeviceMessageFiltersInput::SUBSCRIBE, &subscribe)?;
    let request = CreateDevice::request("meter", hub_id.as_str(), false, false, &filters)?;
    let _prepared = client.prepare(&request, Intent::default().sensitive().iot(&review))?;
    Ok(())
}

fn collect(
    response: ControlResponse<CreateDevice>, hub: ResourceId<'_>,
    store: impl FnOnce(&str, &str, &str) -> Result<(), ContractError>,
) -> Result<(), ContractError> {
    response.with_device_identity(hub, store)?
}
```

- A [filter](https://www.scaleway.com/en/docs/iot-hub/reference-content/devices/)
  with `Accept` permits only the listed filters. `Reject` allows all others,
  including future topics. An empty reject list **allows everything**.
  Local limits: 128 filters and 256 KiB per direction, 65,535 UTF-8 bytes
  each, `+` as a complete level and `#` only as the last complete level.
  Beta name/ID templates require `templates: true`. Review substituted
  names and expansion scope independently; the SDK never evaluates templates.
- Use `InspectDevice` for GetDevice. `Activate` checks a disabled device
  and its full effective policy. `allow_insecure` permits plaintext and
  server-only TLS; disclosure of an ID can then expose device access.
  `multiple` permits shared identity. `Deactivate` and `DestroyDevice`
  are separate operations and never imply credential rotation.
- `ChangeDevice` verifies the old hub, device, destination and final policy.
  Omit unchanged settings. The nullable description may be explicitly
  cleared. A move requires `move_to: Some((&target_hub, cost))` in the same
  project. Use `MoveCost::Quoted(&plan_cost)` with the SDK's bounded
  `PlanCost`, or `MoveCost::NoAdditionalCharge` only after verifying no fee.
  This is local evidence, not a quote lookup or remote spending limit.
  Review charges independently: the pinned ledger classifies UpdateDevice
  as destructive even though moving between hubs can cost extra.
- GetDeviceCertificate requires `InspectDevice` in both decision categories.
  Use `PinDevice` for the verified custom public certificate; this can bypass
  normal hub CA checks. For RenewDeviceCertificate, choose `RenewDevice` and
  `RotateDevice`. Its consuming `with_device_identity` also requires the
  expected device ID. Confirm revocation and client cutover separately.

PEM checks cover framing and Base64, not X.509 validation, possession or
key correspondence. Each block is limited to 64 KiB. Only issuance or
rotation returns private material. The SDK protects its storage and
consuming callbacks expose scoped references. Protect generic views too.
Callers must clear request buffers, input strings and any copies they make.

## Networks and routes

`Bridge` plus `IssueNetwork` permits a new [REST or Sigfox network](https://www.scaleway.com/en/docs/iot-hub/reference-content/networks/).
Both bypass individual devices' filters. Prefer `Prefix::Limited`.
An empty prefix requires `Prefix::EntireHub`. Check the existing count
and protect the one-time token via `with_network_secret(hub, store)`;
the callback receives network ID and secret. `InspectNetwork` and
`DestroyNetwork` are distinct. The local URL policy compares only Paris
HTTPS origins, without paths or credentials. The [Sigfox setup guide](https://www.scaleway.com/en/docs/iot-hub/how-to/setup-use-sigfox-network/)
shows `sigfox.iot.fr-par.scw.cloud`. For REST, the [setup guide](https://www.scaleway.com/en/docs/iot-hub/how-to/setup-use-rest-network/)
directs callers to the issued URL, not a guaranteed fixed hostname.
`rest.iot.fr-par.scw.cloud` is the SDK's conservative fixture allowlist,
not authority to publish. Verify the actual endpoint independently. If a
different origin causes a decode error after creation, reconcile the
network and the potentially lost token before considering another write.

GetRoute uses `InspectRoute` for both action and credentials. Treat the
entire reply as confidential. ListRoutes returns summaries only.
For [message exports](https://www.scaleway.com/en/docs/iot-hub/reference-content/routes/)
use `CreateRoute` or `ChangeRoute` with an exact final `RoutePlan`.
The latter requires a checked full route. Explicitly acknowledge wildcard
subscriptions. Use `DestroyRoute` for removal. Check actual quotas; the
local creation ceilings are 10,000 devices, 100 routes and 100 networks.

- `Export::Bucket` checks bucket, region, object prefix and strategy.
  Per-topic mode overwrites; per-message mode increases object count.
- `Export::Database` checks engine, host, port, database, user and exact
  statement. Supply `DatabasePassword` on creation, rotation or target
  change. Use `InspectRoute` when retaining the password. Verify network
  isolation, TLS and least privilege separately. Use the provider's
  unquoted `$TOPIC` and `$PAYLOAD` parameters. Local statement checks
  are conservative syntax restrictions, not a SQL parser.
- `Export::Rest` checks the final HTTPS URI, method and exact header
  names. SDK policy requires a canonical DNS destination on default TLS,
  without userinfo, queries, percent escapes or fragments. Check DNS,
  endpoint ownership, redirection policy and any credentials separately.
  Up to 32 unique case-insensitive header names are admitted, excluding
  transport headers, MQTT metadata and control tokens. Set `RestHeaders`
  when providing a header map, including removal by replacement. If
  unchanged headers remain, use `InspectRoute`. After a URI or verb
  change replace retained headers explicitly. No headers means
  `Credentials::None` unless providing an explicit map.

## Diagnostics and twins

Use `HubMetrics` or `DeviceMetrics` and an explicit `start_date` matching
the `Window`. Set `through` from a trusted clock. SDK limits are 365 days,
128 series, 32 metadata entries per series and 16,384 samples overall,
subject to a smaller supplied budget. The provider chooses granularity.
Each series must have strictly increasing timestamps inside the reviewed
window and finite numeric samples. `Measurement::sample` preserves the
original numeric spelling.

All six beta operations require `experimental()` as well as `sensitive()`.
Twin IDs and document names are independent path components, not paths
or necessarily UUIDs. Check hub ownership out of band: the response has
no separate parent hub field. `ListDocuments` is metadata only; use
`ReadDocument` for a value.

```rust
use cloud_sdk_scaleway::control::{
    Intent, iot::v1::api::PatchTwinDocument,
    iot_review::{Action, Credentials, Review},
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId, ResourceName};
use cloud_sdk_scaleway::wire::json::decode;

let account = AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?);
let hub = ResourceId::new("33333333-3333-4333-8333-333333333333")?;
let twin = ResourceName::new("meter-17")?;
let document = ResourceName::new("current-state")?;
let version = 8; // Substitute the independently observed version.
let review = Review::new::<PatchTwinDocument>(
    account, Region::FrPar, Some(hub), Action::WriteDocument(twin, document, version),
    Credentials::None,
);
let intent = Intent::default().sensitive().experimental().iot(&review);
let state = decode(br#"{"obsolete":null,"range":[4,null]}"#, 128)?;
let fields = [("state", &state)];
let request = PatchTwinDocument::request(twin.as_str(), document.as_str(), version, &fields)?;
# let _ = (intent, request);
# Ok::<(), Box<dyn core::error::Error>>(())
```

- PUT replaces data. Supply the reviewed version via `PutTwinDocument::VERSION`.
  Only `UnconditionalPut` permits omitting it; this can overwrite a concurrent
  writer and does not guarantee creation.
- PATCH requires a version and nonempty data. Object nulls remove keys;
  arrays replace whole arrays. Responses must advance the reviewed version
  and reflect the controlled values. Numeric spelling comparisons are exact.
  SDK budgets: 16 levels, 4096 values and 256 KiB of field and scalar data.
- `DestroyDocument` checks the observed document identity. `DestroyAll`
  accepts loss of all documents. DELETE has no atomic version guard.

On cancellation, timeout, malformed success or loss of one-time material,
reconcile first. Never replay a possibly sent operation. A missing GET
alone is not proof of deletion; a lost secret may require revocation
and fresh issuance.

Offline checks: `cargo test -p cloud-sdk-scaleway --features control
control::api::tests::iot`, `python3 scripts/check_scaleway_control_execution.py`
and `python3 scripts/check_scaleway_examples.py`.
