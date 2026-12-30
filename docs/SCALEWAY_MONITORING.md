# Scaleway monitoring control (C64)

Enable `cloud-sdk-scaleway/control` for typed Cockpit and DataViz management.
It uses `alloc` without requiring `std`. These calls use the control client
and `X-Auth-Token` on `https://api.scaleway.com` only. No dashboard login,
query, ingestion, notification, export or provisioning happens on its own.

## Scope and evidence

The [December control ledger](../provider-drift/scaleway/contracts.jsonl)
assigns 61 operations, including nine deprecated operations that still have
public contracts:

| Rust module under `control` | Operations | Locality and evidence |
| --- | ---: | --- |
| `cockpit::v1::global` | 11 | Global [Cockpit schema](https://www.scaleway.com/en/developers/api/cockpit/global/v1/schema.yml), SHA-256 `8bcf201f896b11a8e693aeb339905915716ebd28f78f4e2231092eb3c1fffbfc` |
| `cockpit::v1::regional` | 31 | Paris, Amsterdam, Warsaw, Milan [Cockpit schema](https://www.scaleway.com/en/developers/api/cockpit/regional/v1/schema.yml), SHA-256 `2536effcf391fb8a9537c7c5b7cc5a3c5b9bc3e3b8be4f44a2dd1093cadab9c2` |
| `dataviz::v1alpha1::api` | 19 | Paris only, experimental [pinned SDK model](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/dataviz/v1alpha1/dataviz_sdk.go#L1027), SHA-256 `11ff94257246b50b453104a4247bc31dff3ff274d753fe049479718f631dc53d` |

The [experimental contract](SCALEWAY_SDK_EXPERIMENTAL.md) does not assert
a public OpenAPI status code for DataViz. The pinned source distinguishes
JSON from empty success, with the corresponding 2xx policy. No third-party
SDK handles requests. Cockpit uses JSON 200 or the declared empty 204.
HTTP success does not imply a ready or healthy resource.

## Before dispatch

Use one independently selected `monitoring::Review::new::<Operation>` per
operation. Supply the precise project account and locality, including the
organization if known. This applies to catalogs too, even where the wire
has no tenant filter. `Intent::monitoring` replaces previous product
approval. All operations require `sensitive()`: names, contact details,
rule definitions, endpoints, grants and usage can identify private systems.
Keep request targets, payloads, errors from other systems and views private.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{ControlClient, ContractError, Intent,
        cockpit::v1::regional::ListDataSources, monitoring::{Action, Review}},
    identity::{AccountScope, Locality, ProjectId, Region},
};

fn prepare<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
) -> Result<(), ContractError> {
    let review = Review::new::<ListDataSources>(
        AccountScope::Project(project), Locality::Regional(region), Action::Inspect,
    );
    let request = ListDataSources::request(project.as_str())?
        .with(ListDataSources::ORIGIN, "custom")?
        .with(ListDataSources::TYPES, &["metrics"])?
        .with(ListDataSources::PAGE, 1)?
        .with(ListDataSources::PAGE_SIZE, 25)?;
    let intent = Intent::default().sensitive().monitoring(&review);
    let _prepared = client.prepare(&request, intent)?;
    Ok(())
}
```

Inspect the exact prepared bytes privately. Apply an independent
[permit and cost decision](SCALEWAY_WORKFLOWS.md) with a fresh remote-state
check before a one-use dispatch in any of the [three modes](SCALEWAY_CONTROL.md).
Views prove checked fields, not freshness, IAM, ownership absent from the
response, or cost. Reconfirm those facts separately. There is no implicit
retry. After cancellation or a malformed success, reconcile the resource,
delivery and charges before considering another operation.

There are 13 [paginated lists](SCALEWAY_PAGINATION.md). Keep filters,
region, operation and account stable. Page numbers start at 1, page size
is 1 to 100 and `page()` provides the observed count and total. ListAlerts
has a total but no page parameters. It is not a paginated traversal.

## Cockpit grants

CreateToken issues a **regional project token**, not an API key tied by
the server to one data-source ID. Protect its one-time `secret_key`.
Use narrow, disjoint grants, preferably one per issuance. No scope implies
another. The request, review and returned scopes must agree as sets;
a repeated, unknown, missing or additional grant fails validation.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{ContractError, ControlClient, Intent, cockpit::v1::regional::CreateToken,
        monitoring::{Action, Grant, Review}},
    identity::{AccountScope, Locality, ProjectId, Region},
};

fn prepare_reader<T: BoundTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>,
) -> Result<(), ContractError> {
    let grants = [Grant::ReadMetrics];
    let approved = Review::new::<CreateToken>(
        AccountScope::Project(project), Locality::Regional(Region::FrPar),
        Action::IssueToken("orders-reader", &grants),
    );
    let scopes = ["read_only_metrics"];
    let request = CreateToken::request(project.as_str(), "orders-reader", &scopes)?;
    let intent = Intent::default().sensitive().monitoring(&approved);
    let _prepared = client.prepare(&request, intent)?;
    Ok(())
}
```

### Protected handoff

Before issuance, check a fresh source or enabled alert manager against
independently trusted IDs. The [supported endpoint policy](https://www.scaleway.com/en/docs/cockpit/reference-content/cockpit-supported-endpoints/)
and [SDK destinations](SCALEWAY_ENDPOINTS.md) admit **Paris, Amsterdam
and Warsaw only** for HTTP data-plane handoff. Milan management does
not authorize a different region or an invented data-plane origin.
A manager uses its own UUID, never the project or a source UUID.

Record the token ID for revocation in a protected inventory before
consuming the response. `Target` compares the observed URL and derives
the official origin from the caller's IDs, not the URL. The consuming
handoff checks the token's tenant, region, name and selected grant and
installs it in one [C7 credential generation](SCALEWAY_CREDENTIALS.md).
No ordinary owned secret is required. The host and audience storage
must outlive the resulting credentials.

```rust
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp, MAX_SCOPE_VALUE_BYTES};
use cloud_sdk_scaleway::{
    control::{ContractError, ControlResponse,
        cockpit::v1::regional::{CreateToken, GetDataSource},
        monitoring::{Grant, Target}},
    credentials::{Credentials, ProductToken},
    identity::{ProjectId, Region, ResourceId},
};

fn install_reader<'a>(
    observed: &ControlResponse<GetDataSource>, issued: ControlResponse<CreateToken>,
    project: ProjectId<'a>, source: ResourceId<'a>,
    host: &'a mut [u8; 253], audience: &'a mut [u8; MAX_SCOPE_VALUE_BYTES],
    now: CredentialTimestamp, lifetime: CredentialLifetime,
) -> Result<Credentials<'a, ProductToken>, ContractError> {
    let view = observed.data()?;
    let target = Target::source(
        &view, project, Region::FrPar, source, Grant::ReadMetrics,
    )?;
    issued.into_cockpit_credentials(
        target, "orders-reader", host, audience, Some(lifetime), now,
    )
}
```

`Target::manager` accepts only `Grant::AlertManager`. Verify the manager
UUID separately; the control model returns a URL, not a standalone ID.
The C7 owner is project-only, not organization-plus-project. Its single
destination includes region, signal or manager type and UUID. C7 does
**not** encode read versus write within a signal. Retain the reviewed
`Target::grant()` alongside the owner; never relabel a grant on rotation.

| Selected grant | Separate consumer |
| --- | --- |
| `ReadMetrics`, `ReadLogs`, `ReadTraces` | C65 `cockpit::Source::new` and `Session::new` with the corresponding read grant |
| `MetricsRules`, `LogsRules`, `AlertManager` | C65 same-named grant for the rules or manager target, not a query or ingestion grant |
| `WriteMetrics`, `WriteLogs`, `WriteTraces` | C66 `ingestion::Source::custom` for the matching signal, checked `credential_scope` and C7 snapshot |

Use the same trusted project, region and resource ID in both clients.
Do not pass a control token, Grafana password or manager token to an
ingestion path. Write targets must be user-created (`custom` or `external`).
C65/C66 are not dependencies of the control feature. Refer to the
[separate protocol inventory](SCALEWAY_PROTOCOL_INVENTORY.md) for scope.
The handoff does not narrow the server-side token, verify server IAM,
refresh or perform any telemetry.

GetToken and ListTokens are metadata only. DeleteToken requires a
checked token view. Explicitly revoke local generations in addition to
remote removal. Lost one-time material may require reconciliation, remote
revocation and fresh issuance. Protect generic views and clear every
caller-owned input or copy, including in error paths.

## Other Cockpit operations

- `Action::Inspect` handles project inventories and reads without a specific
  target. Use `Get` for a single source. Compare source UUID, kind, region
  and project, including the SRN when returned. Never infer a source from
  its display name. The `GetConfig` response lacks region evidence; keep it
  with the checked request, set `SourcePlan::config_region` to that request's
  region and do not mix observations between regions.
- `SourcePlan` checks effective rates and active series against that
  configuration. On creation omitted limits take observed defaults.
  On update omitted settings retain previous values. Set explicit
  retention days on creation. A shorter period needs `discard_history`
  in addition to the SDK's billable destructive approval. Use
  `Limits::Product` for Scaleway-managed metrics or logs. `EraseSource`
  permits only custom or external sources and destroys stored data.
- `GetUsageOverview` distinguishes samples from bytes and checks the
  interval and origin of each returned category. Use positive whole
  seconds such as `3600s`, up to 366 days. ListProducts returns the
  eligible product catalog; a metric does not imply log availability.
- For GetGrafana and product dashboards, the [IAM migration guide](https://www.scaleway.com/en/docs/cockpit/reference-content/grafana-authentication-with-iam/)
  replaces the old login flow. The SDK checks the exact project IAM
  hostname. `SyncAll` covers **all** data sources and enabled alert
  managers across the applicable regions. It does not grant dashboard access.
- `Review::legacy()` is required only for ListPlans, GetCurrentPlan,
  SelectPlan, ListGrafanaUsers, CreateGrafanaUser, DeleteGrafanaUser,
  ResetGrafanaUserPassword and the two managed-alert toggles. These
  ledger rows are not recommendations or evidence of live availability.
  Never fall back to them. Plan selection checks monthly price, ingestion
  prices and retention against an observed quote. New legacy users
  cannot use `admin`; select viewer or editor explicitly. For reset and
  removal use `Action::ExistingUser` with the original inventory request's
  project and the checked user row. The row alone cannot prove its project.
  Use `into_grafana_password` for the one-time output on creation or reset.

### Alerts and exports

Use a fresh manager view before toggling delivery. `DisableAndClear`
acknowledges contact deletion and disabling managed alerts. `NotifyAll`
sends an actual test alert; it is not a dry run. `Contact` and
`RemoveContact` cover a single default-receiver mailbox. Local syntax
excludes display names, recipient lists and control characters. Inspect
both additional-receiver flags before assuming the recipients are complete.

Use `Rules::Selected` for 1 to 256 unique rule UUIDs. `Rules::All`
requires an explicit empty array, which changes every preconfigured rule.
Only newly changed IDs are returned. ListAlerts requires the checked
source even for the implicit default Scaleway metrics source. The SDK
limits results to 1,024 alerts, 64 annotations per rule, 16 KiB per
expression and 512 source counts. Rule text is data, never executed.

[Exports](https://www.scaleway.com/en/docs/cockpit/how-to/manage-data-exports/)
send Scaleway-managed metrics or logs to **external systems** and can incur
ongoing charges. Verify eligibility and recipient ownership independently.
Regional exporter SRNs use `regions/{region}/exporters/{exporter_id}`,
without a data-source parent. The SDK checks the region and exporter ID
and binds the separate `datasource_id` to an approved source.
Exporters identify their source but not their project. Pass the approved
source views even to ListExporters. `ExportPlan` compares the complete
final selection. `Products::Only` permits up to 128 distinct names;
`CurrentAndFuture` permits the special `["all"]` including new products.
Never interpret empty or missing fields as consent to widen disclosure.

- `ExportTarget::Datadog` checks a recognized HTTPS site and requires an
  explicit new key when creating or changing destination.
- `ExportTarget::Otlp` checks a canonical HTTPS endpoint, up to 32 unique
  header names, and whether to supply replacement headers. Changing
  destination requires an explicit map, even to clear the old headers.
  No transport headers or Scaleway control tokens. Never reuse control
  credentials as arbitrary header values. Review DNS, redirects, ownership
  and authentication out of band.
- Use `with_null(UpdateExporter::DESCRIPTION)` to explicitly clear the
  description. Omission retains data; null cannot clear a destination,
  privilege list or limit. Treat returned metadata as confidential, even
  if keys appear masked. Only a separate status observation establishes
  readiness. Deletion cannot retract previously delivered data.

## DataViz

This is a distinct, experimental managed deployment, not Cockpit's
hosted dashboard. Explicitly opt in using `experimental()`. The
`DeploymentPlan` binds a checked node offer and version, price-related
capacity, beta choice, volume class and bytes, exposure list, metadata
and optional initial username. Use a trusted time to check retirement.
The initial username and password must appear together. The local password
policy requires 12 to 4096 bytes and excludes control characters. Choose
a strong password independently. Never log the body.

Use `Action::Get` for GetDeployment. ListDeployments requires the explicit
project filter even when you supply an organization. All child resources
and changes require an independently checked, current deployment. For
operations without a returned parent ID, retain the original checked
request as association evidence; verify ownership and successful effects
with a subsequent read. The SDK does not convert an endpoint URL into
a trusted client.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, ControlResponse, dataviz::v1alpha1::api::GetDeployment,
        monitoring::{Exposure, Service}},
    identity::{AccountScope, ResourceId},
};

fn verify_service(
    checked: &ControlResponse<GetDeployment>, account: AccountScope<'_>,
    deployment: ResourceId<'_>, endpoint: ResourceId<'_>, network: ResourceId<'_>,
    trusted_url: &str,
) -> Result<(), ContractError> {
    let service = Service {
        account, deployment, endpoint, exposure: Exposure::Private(network),
        name: "grafana", port: 443, url: trusted_url,
    };
    checked.data()?.check_dataviz_service(service)
}
```

- Verify public or private visibility explicitly. The SDK allows at most
  16 endpoint choices and 16 distinct services per endpoint. Check network
  ownership, DNS and TLS separately. The local URL policy rejects credentials
  in authority, queries, fragments, percent escapes and noncanonical ports.
  No advertised URL is fetched. Removing the last endpoint requires an
  additional acknowledgement.
- `Change::Metadata` binds explicit name and tag changes; an empty tag
  array clears tags. `Nodes` sets a new count (SDK limit 1 to 256).
  `Grow` checks a larger, chunk-aligned size against the current volume
  and node offer. A pending upgrade can still report prior capacity.
  Re-read with a bounded deadline and check the target after `ready`.
  `Destroy` covers deletion of deployment and data, not proof of completion.
- `Change::User` binds the exact account for creation, password rotation
  or removal. `Trust` requires an independently checked public certificate
  (one PEM block, up to 64 KiB); it checks framing and Base64 only.
  DownloadDeploymentCertificateAuthority uses the bounded file envelope.
  `with_dataviz_ca` decodes at most 256 KiB into caller storage cleared
  on return. Do not write to the suggested filename, assume key ownership,
  or install trust without independent certificate verification.

## Offline verification

Run `cargo test -p cloud-sdk-scaleway --features control control::api::tests::monitoring`,
`python3 scripts/check_scaleway_control_execution.py` and
`python3 scripts/check_scaleway_examples.py`. The fixtures use synthetic
data and no network, credentials, actual resource provisioning or telemetry.
