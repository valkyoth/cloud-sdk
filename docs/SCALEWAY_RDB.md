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

## Offline verification

After generation, run `cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib control::api::tests::rdb -- --nocapture`.
The mock transport checks exact targets, headers, body presence, bytes and
typed response handling in blocking, Send async and local async modes.
