# Scaleway Managed PostgreSQL and MySQL

The `control` feature exposes `cloud_sdk_scaleway::control::rdb::v1::api`,
under `/rdb/v1/regions/{region}`. Use an admitted regional client for
`fr-par`, `nl-ams` or `pl-waw`. The [pinned public
schema](https://www.scaleway.com/en/developers/api/managed-database-postgre-mysql/v1/schema.yml)
and [checkpoint plan](scaleway-commit-plan.md) describe the HTTP control
plane. This is not a SQL client, database connection, CA installer, object
downloader or backup parser.

## C46: 19 GET operations

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, rdb::v1::api::ListDatabaseBackups,
};

fn main() -> Result<(), ContractError> {
    let list = ListDatabaseBackups::request()?
        .with(ListDatabaseBackups::PROJECT_ID, "11111111-1111-4111-8111-111111111111")?
        .with(ListDatabaseBackups::INSTANCE_ID, "33333333-3333-4333-8333-333333333333")?
        .with(ListDatabaseBackups::PAGE_SIZE, 25)?;
    let intent = Intent::default().sensitive();
    // Supply the request and intent to the independently bound regional client.
    let _ = (list, intent);
    Ok(())
}
```

| Operations | Check | `Intent::sensitive()` |
| --- | --- | --- |
| `ListDatabaseEngines`, `ListNodeTypes` | Versions, settings and size bounds; no implied availability | no |
| `ListInstances`, `GetInstance` | Identity, project/organization, encryption, topology and settings | no |
| `GetEndpoint`, `GetReadReplica` | IP or hostname, port, attachment, parent and region | no |
| `ListSnapshots`, `GetSnapshot` | Identity, source instance, status, timestamps and nullable size | no |
| `ListDatabaseBackups`, `GetDatabaseBackup` | Backup, database, source instance and optional export | yes |
| `ListDatabases`, `ListUsers`, `ListPrivileges`, `ListInstanceACLRules` | Owner, size, admin, grants and network rules | yes |
| `GetInstanceCertificate` | JSON `File` with Base64 content | yes |
| `ListInstanceLogs`, `GetInstanceLog`, `ListInstanceLogsDetails` | Log IDs, daily archive metadata and remote file sizes | yes |
| `GetInstanceMetrics` | Deprecated but still listed: exact timestamp and decimal pairs | yes |

On `ListNodeTypes`, the deprecated `volume_constraint` can be absent or
explicitly null. Use the typed `available_volume_types` entries for
individual capabilities. A supplied legacy constraint is still checked.

Use an account except for the two catalogs. For lists of instances, backups
and snapshots, supply the matching project (organization if bound only to an
organization). Tags are repeated keys, not joined text. Child-only resources
do not necessarily disclose a project or parent; verify access and association
independently. The legacy singular endpoint can omit its ID. Full endpoints
and nested replicas must not contradict their resource or parent. Check an
independently known customer key with `View<Instance>::verify_rdb_key`.
A disabled encryption flag with a key ID is inconsistent. The separate
`rdb/v1/EncryptionApi/GetEncryptionKey` is unlisted-only, not an enabled route.

All lists except the two log lists have one-based page numbers and a maximum
page size of 100. Unpaged log responses are capped at 1,024 entries.
Size fields use checked unsigned integers, not floating point. A zero database
size can mean unavailable or skipped, not necessarily empty. Never infer a
capability or completed state from an unrecognized status, setting or grant.
Metric samples retain their original digits. Require an ordered time window
and monotonic samples within each series. Local limits: 256 series, 8,192
points across the response, 64 metadata entries per series. The shared body
and JSON limits also apply.

### Diagnostic interoperability

- `GetInstanceCertificate` is **JSON**, not a raw stream. The generated view
  exposes the Base64 text. `ControlResponse::with_rdb_certificate` decodes
  into caller scratch, lends the bytes to a callback and clears the scratch
  on success or error. Limit: 256 KiB encoded. Treat filenames as labels,
  never paths. Validate the CA and expected identity independently.
- Log archives and backups are **not in the response**. An optional URL
  is protected, potentially bearer-authorized data. On a log or backup view,
  `verify_rdb_log` or `verify_rdb_backup` checks an expected resource ID,
  exact `ready` status, trusted time, advertised expiry and an independently
  bound S3 origin, path and ordered query. Missing expiry or an unknown state
  cannot establish readiness. A backup can be stored in a different region.
- The check does not mint a request, verify a signature, follow redirects,
  resolve DNS, fetch the URL or authorize reuse of any credentials. Never
  derive the expected target from the reply. A separate application owns
  any retrieval policy; never forward control-plane authentication, log a
  URL or implicitly re-sign it. Protect and erase copies made in callbacks.

## C47: 39 mutations

Before preparing any mutation, construct a `RdbReview` from a separately
approved typed record and the intended account, region and `RdbChange`.
`Intent::review_rdb` borrows the review and replaces the prior product
approval. Default evidence never authorizes a write. Path, body, nested
fields, flags and array order must match exactly, even when two values
would have the same provider default. Object field order is immaterial.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, Intent, RdbChange, RdbEvidence, RdbReview,
              rdb::v1::api::RestoreDatabaseBackup},
    identity::{AccountScope, ProjectId, Region, ResourceId},
    wire::scalar::Timestamp,
};

fn main() -> Result<(), ContractError> {
    // Synthetic independent observations only. No transport is constructed.
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
        .map_err(|_| ContractError::Value)?;
    let id = |s: &'static str| ResourceId::new(s).map_err(|_| ContractError::Value);
    let backup = id("66666666-6666-4666-8666-666666666666")?;
    let source = id("33333333-3333-4333-8333-333333333333")?;
    let destination = id("cccccccc-cccc-4ccc-8ccc-cccccccccccc")?;
    let approved = RestoreDatabaseBackup::request(backup.as_str(), destination.as_str())?
        .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?;
    let review = RdbReview::new(AccountScope::Project(project), Region::FrPar,
                                RdbChange::Restore, &approved)
        .evidence(RdbEvidence::Restore {
            backup, source, database: "shop", destination, target: "staging",
        })
        .privileges()
        .interruption()
        .retention(Timestamp::parse("2026-01-02T00:00:00Z")?, None);
    let intent = Intent::default().sensitive().review_rdb(&review);
    // Present the actual candidate and this intent to a project-bound client.
    // Preparation neither authorizes nor sends the billable destructive action.
    let _ = intent;
    Ok(())
}
```

Independently verify permissions, ownership, remote state, spending ceiling,
engine and offer compatibility, current topology, backup recoverability and
retention obligations. A local review does not prove these facts or close a
race. Use a fresh trusted time, not the timestamp in the example. Obtain the
correct workflow confirmation, cost and permit separately. All rows except
`CreateDatabase` require a fresh remote precondition. Do not retry on a new
node type, higher price, changed credentials, new endpoint or changed state.

### Decision matrix

In this table, S means `Intent::sensitive()`, N `network_change()`,
P `privileges()`, I `interruption()`, R `retention(now, keep_until)`.
Names in the evidence column are `RdbEvidence` variants. `None` for a hold
means independently established absence of a hold. Never drop protection
because an observation was incomplete. A future hold forbids erasure or
an expiry earlier than the hold; schedule and log-policy changes require
a cleared hold.

| Operation | RdbChange | Evidence and consequences |
| --- | --- | --- |
| `CreateInstance` | Provision | S N P; R if disabling backups; the public load balancer is systematic |
| `CloneInstance` | Duplicate | N P; new ID with copied databases, users and grants |
| `CreateInstanceFromSnapshot` | Duplicate | Snapshot, N P; billed new instance, possible settings reset on a smaller node |
| `UpdateInstance` | Configure | R for schedule, storage-region or log-retention changes |
| `UpgradeInstance` | Upgrade | I; Volume for growth; Version, N P for engine replacement |
| `RestartInstance` | Restart | I |
| `ApplyInstanceMaintenance` | Maintenance | Maintenance, I; applicable event in `[start, stop)` |
| `RenewInstanceCertificate` | Renew | S I; prior client trust must be replaced |
| `DeleteInstance` | Delete | N I R; permanent data loss |
| `CreateDatabase` / `DeleteDatabase` | Provision / Delete | Deletion: Database (unmanaged), R |
| `CreateUser` | Credentials / Grant | S; P for administrators |
| `UpdateUser` | Credentials / Grant / Revoke | User, S; P for explicit role assignment |
| `DeleteUser` | Revoke | User, P; preserve another administrator |
| `SetPrivilege` | Grant / Revoke | S P; only `none` is revocation |
| `AddInstanceSettings` / `SetInstanceSettings` / `DeleteInstanceSettings` | Append / Replace / Remove | Settings (mutable names), I; S except DELETE |
| `AddInstanceACLRules` / `SetInstanceACLRules` / `DeleteInstanceACLRules` | Append / Replace or Clear / Remove | N; S except DELETE; extra `all_sources()` for adding or setting full IPv4 or IPv6 coverage |
| `CreateEndpoint` | Attach | N; load balancer or one Private Network |
| `MigrateEndpoint` / `DeleteEndpoint` | Migrate / Detach | Endpoint, N I; check old and new attachments separately |
| `CreateReadReplica` | Provision | ReplicaCount, N; at most three replicas per primary |
| `CreateReadReplicaEndpoint` | Attach | Replica, N; at most one direct and one private endpoint |
| `ResetReadReplica` | Reset | Replica, I R; resynchronization must retain endpoint identities |
| `PromoteReadReplica` | Promote | Replica, N I P; check the resulting instance, not the former primary |
| `DeleteReadReplica` | Delete | Replica, N I R |
| `CreateDatabaseBackup` / `CreateSnapshot` | Capture | R for supplied expiry (required on backup); S for backup |
| `UpdateDatabaseBackup` / `UpdateSnapshot` | Configure | Backup / Snapshot; R for expiry; S for backup even on PATCH |
| `DeleteDatabaseBackup` / `DeleteSnapshot` | Delete | Backup / Snapshot, R; S for backup |
| `ExportDatabaseBackup` | Export | Backup, S; metadata only |
| `RestoreDatabaseBackup` | Restore | Restore, S I P R; destination separately bound |
| `PrepareInstanceLogs` | Export | S; metadata for whole-day archives |
| `PurgeInstanceLogs` | Purge | R; one exact remote log name, no patterns |

### Wire and local policy

- All writes use JSON except bodyless DELETEs. `DeleteInstanceACLRules`
  and `DeleteInstanceSettings` send JSON arrays inside named objects.
  Action POSTs with no parameters send `{}`. `DeleteDatabase`,
  `DeleteEndpoint`, `DeleteUser`, `PurgeInstanceLogs` and
  `RenewInstanceCertificate` require empty 204. Other successes are JSON
  200, including log preparation, export and restore. No raw log/archive,
  SQL dump, database session, redirect or external URL fetch is involved.
- The [body decisions](../scripts/scaleway_catalog/rdb.py) add local
  requirements beyond OpenAPI and the reviewed SDK supplement: an instance
  name, an explicit endpoint specification, a bounded start/end interval
  for preparing logs (at most 31 days), and a named purge. Daily logs may
  include entries outside that interval. `UpdateDatabaseBackup` requires S
  before dispatch because it can return a bearer URL.
- Reject ambiguous nulls, empty PATCHes, controls in names and wildcard
  database/user targets. Use 8 to 128 password characters including upper
  and lower case, an ASCII digit and ASCII punctuation. Use the same borrowed
  protected storage for the approved and submitted passwords, e.g.
  `cloud_sdk_sanitization::SecretBuffer` over mutable caller bytes. Keep it
  alive through review and dispatch. The SDK clears its wire storage; it
  cannot clear original strings, copies made in callbacks or transport logs.
- Use one upgrade target. Block storage size is an integer byte count,
  never a floating-point unit conversion. Local growth needs a larger size
  aligned to the reviewed positive chunk and no larger than the offer.
  No HA or encryption disablement through upgrade. Explicitly decide endpoint
  migration in a major upgrade. Validate engine support, availability,
  backups and maintenance applicability independently before dispatch.
- ACL requests require network-aligned CIDRs. The SDK checks the union
  of submitted prefixes per address family, including split ranges.
  Append requests do not include prior rules. Review the combined result
  against a fresh ACL listing before appending, or replace the full list.
  Private service IPs are host
  addresses with a prefix, or select IPAM, never both. Arrays of settings,
  names, tags and ACLs are bounded to 256, setting values and ACL descriptions
  to 4,096 bytes. An empty ACL replacement requires Clear. DELETE list
  replies do not unambiguously say removed versus remaining; read back the
  actual configuration. Verify all metadata, attachment and permission
  changes independently before dependent work.

### Readiness and reconciliation

A checked HTTP exchange consumes the attempt, not the remote task. Use
`rdb_task(account, region, selection)` on a fresh typed `GetInstance`,
`GetReadReplica`, `GetSnapshot`, `GetDatabaseBackup` or `GetInstanceLog`
record with the existing `workflow::TaskWaiter`. Use a fresh selection per
attempt, parent, target and cost decision. Only issue a separately authorized
GET when the waiter admits it, respecting Retry-After independently. Pass
the checked GET reply to the record's `rdb_observation` with the same scope
and selection; also pass the expected primary for replicas, source for
snapshots, or source and database for backups. Some children omit project
and log parent IDs; bind those independently and use the same scoped client.
Missing or conflicting identity cannot complete a watch.

Only `ready` means the watched resource is ready. Known in-progress states
wait; errors, deletion, locks and unrecognized states do not complete.
Cancel the local waiter on contradictory evidence. This never cancels a
server task. A ready source backup does **not** prove destination recovery.
`RestoreDatabaseBackup` returns a backup, not the destination database.
When the destination name is omitted it must match the backed-up name.
Check the destination, owners, grants and data independently. Verify new
IDs after clone, promotion, snapshot restore or engine replacement; validate
endpoints, trust, engine version, offer and encryption before switching
clients. Check absence and retained children independently after deletion.
Use the C46 handoff checks separately for downloads.

For a possibly sent or cancelled attempt, retain the authorized handle and
reconcile only after independent evidence, including partial effects. A
decode failure after a received response also requires independent checks;
the attempt remains spent. Never infer that a timeout prevented an effect.
There is no automatic failover, promotion, deletion, rollback or retry.
A new attempt requires a new state check, review, cost decision and permit.

## Offline verification

After generation, run `cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib control::api::tests::rdb -- --nocapture`.
The mock transport checks exact targets, headers, body presence, bytes and
typed response handling in blocking, Send async and local async modes.
