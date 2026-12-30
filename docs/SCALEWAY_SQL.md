# Scaleway Serverless SQL

The `control` feature exposes the [Serverless SQL HTTP API](https://www.scaleway.com/en/developers/api/serverless-databases/serverless-sql-databases)
under `control::serverless_sqldb::v1alpha1::api`. The pinned service is regional
(`fr-par`). Its ten operations manage databases and backups and list PostgreSQL
versions. SQL queries and database authentication belong to a separate PostgreSQL
client. The SDK never dials a returned database endpoint or follows an export link.

## Prepare a scaling change

```rust
use cloud_sdk_scaleway::control::{
    Intent, SqlReview, serverless_sqldb::v1alpha1::api::UpdateDatabase,
};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let database = "33333333-3333-4333-8333-333333333333";
let request = UpdateDatabase::request(database)?
    .with(UpdateDatabase::CPU_MIN, 0)?
    .with(UpdateDatabase::CPU_MAX, 2)?;
let intent = Intent::default().serverless_sql(SqlReview::Scale {
    database, minimum: 0, maximum: 2,
});
# let _ = (request, intent);
# Ok(()) }
```

Pass the request and intent to a project-scoped
[client and review flow](SCALEWAY_CONTROL_EXECUTION.md). Obtain a fresh state
observation, inspect the prepared fields and authorize the cost and disruption
separately. For a one-field PATCH, the second value in the review must be the
observed unchanged limit. The API has no atomic comparison with that observation.
A concurrent change can cause a reply mismatch **after** delivery; reconcile the
actual state instead of retrying automatically.

- The reviewed [autoscaling envelope](https://www.scaleway.com/en/docs/serverless-sql-databases/reference-content/serverless-sql-databases-overview/)
  permits a zero floor, a positive ceiling up to 15 vCPU and a floor no larger
  than the ceiling. Idle compute does not stop storage charges. Current usage is
  an observation, not a quotation. Check applicable quotas and prices separately.
- Include the exact project on `ListDatabases` and `CreateDatabase`. The create
  body has no organization field; the account context and returned organization
  are checked separately. An empty `srn` on `ListVersions` means no
  reference was supplied; the version and region must still match. Nonempty
  SRNs must identify the exact version. This exception never applies to
  database or backup replies, including a database's nested version.
  For non-version resources, validate the ID, region,
  project, organization when known and any returned SRN. The service prefix in a
  resource name is `serverless-db`, unlike the path segment `serverless-sqldb`.
- `SqlReview::Create` binds the exact account scope, region, database name,
  CPU bounds and optional backup. Approve an explicit major version with
  `Some("16")`, for example, or use `None` only to accept the service default.
  `Restore` binds both IDs before overwriting live data; `Delete` binds one UUID.
  Confirm the backup's project, age and availability before either restore path.
- Backup reads and `SqlReview::Export` also require `Intent::sensitive()`.
  Download links are confidential untrusted metadata. Never log or automatically
  fetch them. Review retention, expiry, destination and export costs independently.
- Bound [page counts, elapsed time and rate waits](SCALEWAY_PAGINATION.md).
  The source declares no special SQL request quota beyond the general policy.
  Observe `creating`, `restoring` or `deleting` with bounded follow-up reads;
  unknown, locked and error states do not establish readiness.
