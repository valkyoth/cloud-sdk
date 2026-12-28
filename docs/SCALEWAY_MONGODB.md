# Scaleway Managed MongoDB (C49)

Enable `control` and use the [typed control client](SCALEWAY_CONTROL.md).
The [locked public schemas](SCALEWAY_SOURCE_INVENTORY.md) admit **26**
`control::mongodb::v1::api` operations and **22** under
`control::mongodb::v1alpha1::api`. Both are published management APIs;
neither requires experimental consent. Use a project, optionally with its
organization, and `Locality::Regional(Region::FrPar)`. Never fall back
between tracks. The only control origin is `api.scaleway.com`, using the
regular authenticated control transport. No endpoint discovery or forwarding
to database hosts is performed.

An Instance is the cluster. There is no separate C49 cluster, log, metric,
backup-file download, database-write or native MongoDB operation in the
pinned ledger. Snapshots are the backup surface. No BSON, queries, shell,
driver authentication, management by connection URI, or database document
size promise is implied. Treat all output, including settings, DNS, roles,
names, tags and certificates, as protected data, not connection authority.

## Exact selection

Paths below are relative to `/mongodb/{track}/regions/fr-par`. `I` means
`instances/{instance_id}`, `S` means `snapshots/{snapshot_id}` and `M` means
`maintenances/{maintenance_id}`. Use the generated `request`, `object`,
`with` and field markers; the table is not a request-string API. Success
is HTTP 200 JSON except the two explicit 204s. A 200 may describe work
still pending or a resource in an error state.

| Operation | Method and suffix (v1 unless noted) | Decision or checks |
| --- | --- | --- |
| `ListNodeTypes` | GET `node-types` | `include_disabled` (alpha: `include_disabled_types`); only v1 has `project_id`. CPU, memory, stock and disk bounds. |
| `ListVersions` | GET `versions` | Optional exact `version`. Two components in v1, three in alpha. Release dates in v1; setting constraints in alpha. |
| `ListInstances` | GET `instances` | Explicit `project_id`, optional organization, substring name, repeated tags (all must match), ordering and v1-only `has_maintenance`. |
| `GetInstance` | GET `I` | UUID, project, regional identity, topology, storage, endpoint and schedule checks. |
| `CreateInstance` | POST `instances` | `CreateInstanceFields` with explicit volume, endpoints, password and initial administrator. Catalog and public-exposure review. |
| `UpdateInstance` | PATCH `I` | Nonempty name/tags patch or v1 schedule changes; separate schedule consent. |
| `UpgradeInstance` | POST `I/upgrade` | Exactly one of `volume_size_bytes` or advertised newer `version`. Alpha requires `volume_size` only. |
| `DeleteInstance` | DELETE `I` | Recovery and dependency review. Returns an Instance, not a 204. |
| `GetInstanceCertificate` | GET `I/certificate` | Sensitive JSON `File` with safe basename, certificate media type and nonempty base64 content; not raw bytes or trust verification. |
| `CreateEndpoint` | POST `endpoints` | Body `instance_id` and one `endpoint`; match the exact attachment on return. |
| `DeleteEndpoint` | DELETE `endpoints/{endpoint_id}` | Must belong to checked parent; separately consent to losing the last endpoint. Empty 204. |
| `ListUsers` | GET `I/users` | Sensitive current grants, optional user name and ordering. |
| `CreateUser` | POST `I/users` | Name and password; no implicit grant accepted. |
| `UpdateUser` | PATCH `I/users/{name}` | Password only. Checked user and grants must be preserved. |
| `DeleteUser` | DELETE `I/users/{name}` | Checked user, alternate administrator. No v1 body; alpha requires `{}`. Empty 204. |
| `SetUserRole` | PUT `I/set-user-roles` (alpha `I/roles`) | Full replacement for `user_name`, not an additive grant. |
| `ListSnapshots` | GET `snapshots` | Explicit `project_id` and verified sources; optional `instance_id`, organization, name and order. |
| `GetSnapshot` | GET `S` | Checked source instance and exact snapshot UUID. |
| `CreateSnapshot` | POST `snapshots` (alpha `I/snapshots`) | v1 `instance_id` in body, alpha in path; both take name and optional `expires_at`. |
| `UpdateSnapshot` | PATCH `S` (alpha POST `S`) | Nonempty rename and/or expiration update. |
| `DeleteSnapshot` | DELETE `S` | Independently reviewed retention decision. Returns a Snapshot. |
| `RestoreSnapshot` | POST `S/restore` | Billable, destructive approval for a **new** instance. See below. |
| `ListDatabases` | GET `I/databases` | v1 only. Sensitive ordered database names. |
| `ListMaintenances` | GET `maintenances` | v1 only. Required `instance_id` query; optional order. |
| `GetMaintenance` | GET `M` | v1 only. Parent, window and one workflow. |
| `ApplyMaintenance` | POST `M/apply` | v1 only. JSON `{}`; checked planned, unapplied maintenance. Match the workflow on return. |

All list operations use `page` from 1, `page_size` from 1 to 100 and body
`total_count`. Read `ControlResponse::page` and retain the original filters,
account, version and locality across [page observations](SCALEWAY_PAGINATION.md).
A single page is not proof of absence. Never follow a returned URL.
Unknown, duplicate or unscoped identities cannot be used to approve a change.

```rust
use cloud_sdk_scaleway::control::{ContractError, Operation, mongodb::v1::api::ListInstances};
use cloud_sdk_scaleway::identity::{Locality, Region};

let _route = ListInstances::route(Locality::Regional(Region::FrPar))?;
let _request = ListInstances::request()?
    .with(ListInstances::PROJECT_ID, "11111111-1111-4111-8111-111111111111")?
    .with(ListInstances::TAGS, &["team=api", "prod"])?
    .with(ListInstances::PAGE, 1)?
    .with(ListInstances::PAGE_SIZE, 20)?;
# Ok::<(), ContractError>(())
```

## Review and provenance

1. Use `Intent::default()` for catalog and Instance reads. Verify the
   selected project independently. Instance results require a project ID
   and region. Where present, organization and resource SRNs must also
   agree with the selected scope. Alpha does not expose the organization.
2. For every other call bind `MongoDbReview::for_request(account, region,
   &request)` to an independently approved record. Use `.instance(&source)`
   or `.alpha_instance(&source)` with the checked `GetInstance` reply,
   except when provisioning a new instance or listing snapshots for an
   entire project. Bind the parent **before** its users and snapshots.
   All live changes require a ready parent. Names, arrays, nested values,
   field presence and password storage must match the approved request.
3. For each write use `.change(MongoDbChange::...)` with the corresponding
   operation (exceptions: `ReplaceRoles` and `Restore`). Supply the bound
   decision with `Intent::default().mongodb(&review)`; a different product
   approval replaces it. Add `.sensitive()` for `CreateInstance`, certificate
   and database reads, `ListUsers`, `CreateUser`, `UpdateUser` and `SetUserRole`.
   Neither consent replaces IAM or the execution permit.
4. Bind `.nodes(&offers)` or `.alpha_nodes(&offers)` from the applicable
   `ListNodeTypes` page for provisioning, disk growth and restore. Verify
   catalog account and freshness independently: offers do not echo the
   requester. For creation or an engine upgrade, also bind a fresh
   `ListVersions` page with `.versions(&page, now)` or
   `.alpha_versions(&page, now)`. The target must be listed, released
   and before end-of-life where dates are provided. Check omitted dates,
   beta eligibility, quotas and cost independently. New allocations require available or low stock.
   A disk must fit the offer's minimum, maximum and chunk increments.
   Disk upgrades must strictly increase the observed size.
5. For `UpdateUser`, `DeleteUser` and `SetUserRole` provide `.users(&page)`
   or `.alpha_users(&page)` from `ListUsers` for the bound instance.
   Confirm that exact origin independently. User, database, certificate
   and endpoint replies do not normally identify the parent. Deletion
   returning 204 cannot prove that other access paths survived.

### Topology and privilege

- The quickstarts specify one or three nodes. Use `node_amount` with
  `VolumeInput::{TYPE_, SIZE_BYTES}` in v1, `node_number` and
  `CreateInstanceRequestVolumeDetails::{VOLUME_SIZE, VOLUME_TYPE}` in
  alpha. Despite array notation in some quickstart examples, the schemas
  and pinned SDK model a single volume **object**. Types are `sbs_5k`
  and `sbs_15k`. Returned sizes use `size_bytes` or alpha `size`.
- Choose one public or private network per spec. The public arm is
  `public_network` (alpha `public`); private requires a Private Network
  UUID and independent ownership/connectivity checks. Explicit `[]` at
  creation requests provider generation: treat it as public, require
  `public: true` and verify the resulting exposure. The response carries
  a single `dns_record` in v1 versus `dns_records` and `ips` in alpha.
  Updates and upgrades must preserve the checked endpoint IDs and networks.
- v1 schedule changes use `snapshot_schedule_frequency_hours`,
  `snapshot_schedule_retention_days` and `is_snapshot_schedule_enabled`.
  Require `schedule: true` for any of the three, including disablement;
  positive counts must fit the signed response fields. Do not send null
  to mean unchanged. An upgrade in progress can still report the original
  size or engine. Poll a new checked read to readiness under a deadline.
- The initial user has administrative access across databases. Role scopes
  require exactly a named `database_name` (alpha `database`) or
  `any_database: true`. `read_write`, `db_admin`, `sync`, global scope and
  reads of `admin`, `config` or `local` require `elevated: true`. Ordinary
  scoped `read` does not. An empty role array requires `revoke_all: true`.
  Check for lockout and ensure a second administration path. A changed
  grant set, even in a password-only reply, must be reconciled.

## Backup and recovery

Snapshot IDs are not account credentials. Neither track supplies reliable
project or organization fields on the Snapshot itself. Bind a source from
the same account, region and track. Project-wide `ListSnapshots` instead
requires `.snapshot_inventory(&ids)` containing independently verified
instance UUIDs; each returned parent must be in it. For a retained snapshot
whose source was deleted, use a previously checked source with separately
verified historical ownership. Do not infer identity from its display name.

For snapshot update, deletion or restore, also supply `.snapshot(&saved)`
or `.alpha_snapshot(&saved)` with the corresponding checked `GetSnapshot`.
These operations bind the exact ID and source. Delete only ready or failed
backups after checking retention. Update and restore require `ready`, a
known unexpired timestamp or explicit null expiry and a trusted current UTC
instant. Missing expiry is not evidence that the backup never expires.
Reject in-progress restore, creating, locked, unknown or invalid states.

Restore never authorizes overwrite. Verify the complete project and region
inventory and concurrent operations first. Include reserved names and
unresolved earlier attempts in `occupied` as (name, ID) pairs. Supply `None` only for reserved names
without an assigned ID. A returned ID cannot reuse any known instance.
The new name must differ from
that inventory and both the current and historical source names. Verify
credential continuity and possible public exposure. The provider chooses
the restored size; ensure capacity for the backup, check the fresh ID,
project, region, node count, node type and volume type, then inspect the
actual restored resource before any client cutover. Alpha uses a nested
`RestoreSnapshotRequestVolumeDetails` instead of v1's direct `volume_type`.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, ControlResponse, Intent, MongoDbChange, MongoDbReview,
        mongodb::v1::api::{GetInstance, GetSnapshot, ListNodeTypes, RestoreSnapshot}},
    identity::{AccountScope, Region, ResourceId},
    wire::scalar::Timestamp,
};

fn review_recovery(
    account: AccountScope<'_>, source: &ControlResponse<GetInstance>,
    snapshot: &ControlResponse<GetSnapshot>, nodes: &ControlResponse<ListNodeTypes>,
    snapshot_id: &str, occupied: &[(&str, Option<ResourceId<'_>>)], now: Timestamp,
) -> Result<(), ContractError> {
    let request = RestoreSnapshot::request(
        snapshot_id, "recovery", "mgdb-pro2-l", 3, "sbs_5k",
    )?;
    let review = MongoDbReview::for_request(account, Region::FrPar, &request)
        .instance(source).snapshot(snapshot).nodes(nodes)
        .change(MongoDbChange::Restore { now, occupied });
    let _intent = Intent::default().mongodb(&review);
    // Pass &request and this intent to the same scoped client's prepare.
    Ok(())
}
```

## Execution and limits

Use `read_blocking`, `read_async` (Send) or `read_local_async` for reads.
For mutations use `prepare`, inspect the protected bytes only in a scoped
callback, then `review` with the generated `Operation::RISK`, fresh satisfied
remote evidence and a short-lived permit. Confirm the exact cost and/or
destructive impact where required. Authorize once and use
`execute_blocking`, `execute_async` or `execute_local_async`. No SDK call
orders another service, retries or waits for eventual consistency.

A contract failure before dispatch has not sent the request. Treat
cancellation after reservation as possibly sent, even before polling.
Keep the dispatch handle and reconcile only from fresh independent evidence.
A 409, timeout, malformed success or rejected scope echo is **not** retry
permission. A decode error after HTTP success leaves delivery checked, not
proof that the change failed. Inspect actual resources, grants or active
work before a new decision; never replay restore, creation or rotation.

The shared [bounded codecs](SCALEWAY_WIRE.md) and control decoder limit
management JSON to 8 MiB and depth 32, with separate caller-buffer, field,
collection and page bounds. Additional conservative client limits (not
provider quotas): 255 bytes per label, 63 bytes per user/database name,
1024 bytes per password, 64 roles or tags, 16 endpoints, 32 addresses
per array, 128 settings, 4096 reviewed sources or occupied names and
262144 bytes of encoded certificate content. Reject missing identities,
malformed selections and invalid nulls before granting authority. The caller
must protect and clear password storage, inspected output and any copies.
Never log an inspected request, connection details, certificates or replies.

Offline coverage: `cargo test -p cloud-sdk-scaleway --features control --lib control::api::tests::mongodb`.
The exact-exchange fixtures cover both tracks in all three modes without
live service calls. The pinned schemas are [v1](https://www.scaleway.com/en/developers/api/managed-database-mongodb/v1/schema.yml)
and [v1alpha1](https://www.scaleway.com/en/developers/api/managed-database-mongodb/v1alpha1/schema.yml);
the offline SDK cross-check uses `api/mongodb/{track}/mongodb_sdk.go` at
`12bf62aead45535f1a6f537530fa84e81b78a2e5`.
