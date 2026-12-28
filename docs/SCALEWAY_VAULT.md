# Scaleway vault operations

Enable `control`. The regional control client uses the reviewed destination at
`api.scaleway.com`. Select the service, region and account explicitly. There
is no credential discovery, local cryptographic engine or secondary call.

- [Key Manager v1alpha1](https://www.scaleway.com/en/developers/api/key-manager/v1alpha1/schema.yml):
  `control::key_manager::v1alpha1::api`, 17 administration operations.
- [Secret Manager v1beta1](https://www.scaleway.com/en/developers/api/secret-manager/v1beta1/schema.yml):
  `control::secret_manager::v1beta1::api`, 19 administration operations.
  `BrowseSecrets`, `ListSecretTypes` and `ListTags` follow the pinned
  [SDK projection](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/secret/v1beta1/secret_sdk.go)
  and additionally need `Intent::experimental()`. No external SDK runs.

## Review and dispatch

Use `Intent::default().sensitive()` for private metadata. For changes,
version lookups, public key retrieval and imports, also supply
`.vault(project, region, now, &action)`. The last product review replaces
all previous product decisions. Construct `Action` under `control::vault`
with a trusted current timestamp, independently checked ownership and
fresh settings. Never put sensitive data in a name, description or tag.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::{ProjectId, Region, ResourceId};
# use cloud_sdk_scaleway::wire::scalar::Timestamp;
# fn inspect<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     now: Timestamp, id: ResourceId<'_>, expected_revision: u32,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{Intent, vault::{Action, secret::Selector}};
use cloud_sdk_scaleway::control::secret_manager::v1beta1::api::GetSecretVersion;

let request = GetSecretVersion::request(id.as_str(), "latest_enabled")?;
let action = Action::InspectVersion(id, Selector::LatestEnabled(expected_revision));
let intent = Intent::default().sensitive().vault(project, region, now, &action);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

Review the complete prepared target and body privately; do not log the
inspection callback. Independently confirm the [cost and effects](SCALEWAY_WORKFLOWS.md)
and any remote-state checks, then authorize one blocking, Send async or
local async dispatch. Keep the plan for reconciliation. The local snapshot
is not a remote compare-and-swap. Provider state can change after review.
A rejected reply, cancellation or lost connection can follow a completed
operation. Never automatically repeat a destructive, billable or one-time call.

Use an unscoped client only for `ListAlgorithms`. On a project client,
explicitly filter `ListKeys`, `ListSecrets` and `BrowseSecrets` by project.
An organization-only client can inventory keys or secrets across projects
with an explicit organization filter, subject to provider permissions.
All other operations require a project. Verify ownership independently for
ID-only requests, particularly those whose responses cannot echo a project.
Follow [checked page observations](SCALEWAY_PAGINATION.md) using the same
filters, region and authority. Page numbers start at 1, sizes at 1 through 100.

## Administration

Vault response objects reject unknown fields, unknown enum values, missing
identity or lifecycle evidence, mismatched SRNs and inconsistent filters.
A new provider shape needs review. This is intentionally narrower than the
wire schemas. Use distinct tags (64 maximum, 128 bytes each), names up to
255 bytes, absolute paths up to 1024 bytes with no traversal or encoded
separators, and descriptions up to 4096 bytes. Do not send null patches.
Omitting a policy retains it; replacement needs explicit review. An empty
tag array is an intentional removal.

For keys, select one algorithm in its documented usage family and specify
origin, protection level and the inverse `unprotected` flag. Check locks and
the observed rotation count. Automatic schedules require managed material;
use a protobuf duration of 24 hours through 365 days and, when setting a
next rotation, a future RFC 3339 timestamp. Re-read before a scheduled
rotation. A manual rotation must advance the count by exactly one. Verify
external dependencies and assume permanent data loss on deletion, including
loss of access to data keys. Delete external material by a checked live
rotation index only. An empty success carries no new state observation.

For secrets, explicitly choose kind, folder, protection and either a verified
customer key or provider-managed internal encryption. Track managed status and
both product grants. Adding an owner grants management and access. Deletion
requires an unprotected, unshared resource. A version number starts at one;
do not infer the latest revision from the count. Metadata aliases `latest`
and `latest_enabled` require a pinned numeric resolution. Mutations use
canonical numeric revisions only. An expiration needs an explicit action
and single-use flag and at least one trigger (single access, TTL of 1 second
through 365 days, or an absolute version expiry). An expiry may delete data.

Treat every delete as permanent. Restore only from confirmed scheduled
state with the original request timestamp and a separately verified,
exclusive deadline. The version schema documents seven days; the SDK
rejects longer version windows and never assumes that grace period for
a whole secret or key. Deleted versions cannot be recovered.

## Wrapped import

Only the wrapped path is admitted for a pending external key. Pass the same
`key::ImportPlan` to `Change::Parameters` and `into_import_token`. The response
binds the key ID but does **not** echo the project, region or wrapping choice.
Keep the plan with its original attempt. Provide two separate 16 KiB scratch
buffers. After checking trust independently, use `with_public_key` with an
approved external implementation. No key validation or wrapping is performed
locally. A `GetPublicKey` PEM is inert text, not evidence of trust.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::ProjectId;
# use cloud_sdk_scaleway::identity::Region;
# use cloud_sdk_scaleway::wire::scalar::Timestamp;
# use cloud_sdk_scaleway::control::vault::key;
# fn stage<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     now: Timestamp, observed: key::Snapshot<'_>, token: &key::ImportToken<'_>,
#     wrapped: &mut [u8],
# ) -> Result<(), ContractError> {
use cloud_sdk_sanitization::SecretBuffer;
use cloud_sdk_scaleway::control::{Intent, vault::Action};
use cloud_sdk_scaleway::control::key_manager::v1alpha1::api::ImportKeyMaterial;

let guard = SecretBuffer::new(wrapped);
let input = key::Import { token, wrapped: &guard, salt: None };
let record = input.record()?;
let request = ImportKeyMaterial::request(observed.id.as_str())?
    .with(ImportKeyMaterial::ENCRYPTED_KEY_MATERIAL, &record)?;
let action = Action::Key(observed, key::Change::Import(input));
let intent = Intent::default().sensitive().vault(project, region, now, &action);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

The SDK checks the exact guarded ciphertext buffer, its length for the
reviewed wrapping choice, the token allocation and any separately guarded
salt (maximum 1024 bytes). It rejects the deprecated plaintext field.
Drop the token and guards after one attempt; they clear the scratch,
including on early return. The caller must enforce token freshness, avoid
reusing the result for a second plan, and protect any copies made via
generated field observations or callbacks. No token is written to a log.
