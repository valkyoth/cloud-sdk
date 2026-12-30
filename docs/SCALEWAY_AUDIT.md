# Scaleway Audit Trail and Environmental Footprint

Enable `control`. [Audit Trail](https://www.scaleway.com/en/developers/api/audit-trail/)
uses `control::audit_trail::v1alpha1::api` in `fr-par` or `nl-ams`.
[Environmental Footprint](https://www.scaleway.com/en/developers/api/environmental-footprint/metrics)
uses the global `control::environmental_footprint::v1alpha1::user` API. Use a
separate [official route and client](SCALEWAY_CONTROL_EXECUTION.md) for each.

## Narrow an event query

```rust
use cloud_sdk_scaleway::control::{Intent, audit_trail::v1alpha1::api::ListEvents};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let organization = "22222222-2222-4222-8222-222222222222";
let project = "11111111-1111-4111-8111-111111111111";
let query = ListEvents::request(organization)?
    .with(ListEvents::PROJECT_ID, project)?
    .with(ListEvents::RECORDED_AFTER, "2026-01-01T00:00:00Z")?
    .with(ListEvents::RECORDED_BEFORE, "2026-01-02T00:00:00Z")?
    .with(ListEvents::PAGE_SIZE, 25)?;
let intent = Intent::default().sensitive();
# let _ = (query, intent);
# Ok(()) }
```

Pass this query to a client for the same organization and project. System and
authentication events are organization-wide; a project-scoped client cannot
silently broaden a query. Combined results require exactly one non-null event
kind. Treat identifiers, source IPs, principals, payloads, rule text, cursors
and export locations as sensitive. Do not execute returned text, trust links
or use audit data as authorization. The current and deprecated resource-type
vocabularies are not interchangeable. To filter contract-signature events,
use `ListEvents::RESOURCE_TYPE` with `"account_contract_signature"`. This
does not attest that any particular terms were accepted.
For account folders, use `"account_folder"`. The optional
`account_folder_info` marker is an empty object and cannot appear alongside
another resource information variant.
The SDK cannot prove an event stream is
complete or that every supported service appears in the audit log; check
[provider coverage](https://www.scaleway.com/en/docs/audit-trail/reference-content/adt-supported-endpoints/).

Provide both time bounds to fix a window (up to 31 days by SDK policy).
An omitted endpoint relies on provider defaults. Use a bounded
[cursor walk](SCALEWAY_PAGINATION.md) over the same filters; protect the token.
Event pages and export-job pages accept at most 100 records. Non-paginated
product and alert-field lists must agree with the reported total.

## Alerts and exports

Use `AuditReview::new::<Operation>` and `Intent::audit` to bind independent
review to the organization, region and exact operation before preparing a
change. This is additional to the single-use permit. Inspect the complete
prepared request and independently verify permissions and current state.

- Testing an alert predicate never grants creation. Predicate approval covers
  exact text (at most 16 KiB), positive occurrences and a positive window
  up to seven days. The provider evaluates the expression, not this library.
  Enable, disable and replacement bind the ordered rule IDs. An empty
  replacement requires `AuditChange::DisableAll`. Verify the resulting state.
- Updating the trail binds the exact receiving Cockpit project. For S3 exports,
  approve the bucket, its region, optional project and prefix separately.
  Verify destination ownership, cost, retention, access and data residency.
  Choosing an omitted field approves the service default. An unexpected echo
  of a destination requires reconciliation, not an automatic retry.
- Export jobs are asynchronous; a successful request is not an attestation of
  object delivery. Deleting a job does not delete exported objects. Reconcile
  data in the independent storage account with separately authorized access.

## Impact units and reports

`GetImpactData` uses an exclusive end; `GetImpactReportAvailability` accepts an
inclusive end, including a one-instant search. Explicit ranges are capped at
3,660 days. Select only approved project IDs. Region and zone filters must
agree. Read `Impact::KG_CO2_EQUIVALENT` in kilograms and `Impact::M3_WATER_USAGE`
in cubic metres through `Observed::inspect`; numeric strings retain their
original JSON number spelling. Missing figures are not zero. Region, zone and
SKU results can represent different aggregation levels. Do not sum them twice.

`DownloadImpactReport` is a POST for an organization-wide monthly or yearly
report. Bind the exact period and type with `AuditChange::Report`. Decoding
checks the content type, PDF prefix and a 1 MiB decoded cap, also subject to
the smaller of the JSON and response-buffer limits. Use `with_impact_pdf` with
caller-owned scratch; it clears the entire scratch buffer after the callback,
on failure and during unwinding. The name is untrusted metadata. The SDK
does not sanitize PDF objects, interpret filenames, create files or open a
viewer. Isolate any further parsing and protect any copies independently.
