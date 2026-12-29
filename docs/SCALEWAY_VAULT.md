# Scaleway vault operations

Enable `control`. The regional control client uses the reviewed destination at
`api.scaleway.com`. Select the service, region and account explicitly. There
is no credential discovery, local cryptographic engine or secondary call.

- [Key Manager v1alpha1](https://www.scaleway.com/en/developers/api/key-manager/v1alpha1/schema.yml):
  `control::key_manager::v1alpha1::api`, 17 administration operations.
- [Secret Manager v1beta1](https://www.scaleway.com/en/developers/api/secret-manager/v1beta1/schema.yml):
  `control::secret_manager::v1beta1::api`, 19 administration operations.
  `BrowseSecrets`, `ListSecretTypes` and `ListTags` follow the pinned
  [SDK projection](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/secret/v1beta1/secret_sdk.go)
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

## Secret values

The same Secret Manager client adds three billable, potentially destructive
operations: `CreateSecretVersion`, `AccessSecretVersion` and
`AccessSecretVersionByPath`. Even GET requires a cost and destructive permit,
since access itself can disable or delete a version. Do not retry on uncertain
delivery. Verify state independently without fetching the payload again.

Use `Action::Publish` with a `secret::Publish` that includes the exact guarded
payload (1 through 65,536 bytes), independently observed latest revision or
`None` for an empty container, explicit `disable_previous`, and optional
`crc32`. Never infer the next number solely from the version count. Only an
enabled predecessor may be deliberately disabled. The reply must identify
the next revision as enabled and latest, with the expected parent and
inherited expiration. Recheck the predecessor separately: the returned
version cannot prove its state. The API verifies supplied CRC32 on creation;
the SDK binds the caller-supplied number but does not calculate checksums.

For `Action::Access`, supply `secret::Access` with an `Address`, `Selector`,
observed `Version`, `OnAccess` effect and expected stored checksum (or `None`
for absence). The response must match the pinned UUID, revision, kind and
checksum before disclosure. Verify independently that the secret is not
managed, locked or scheduled and that the version is enabled and unexpired.
If the parent has an expiry policy, version properties must be observed.
For a single-use version only an ID plus numeric selector is accepted. A
mutable name or moving alias could consume the wrong value before a mismatch
is detected. Path access always requires the exact project, name and folder
and an independent UUID. Prefer immutable selectors even for ordinary reads.

```rust
# use cloud_sdk_scaleway::control::{ControlResponse, ContractError};
# use cloud_sdk_scaleway::control::secret_manager::v1beta1::api::AccessSecretVersion;
# use cloud_sdk_scaleway::identity::ResourceId;
# fn receive(response: ControlResponse<AccessSecretVersion>, expected: ResourceId<'_>,
#     revision: u32, accept: impl FnOnce(&[u8])) -> Result<(), ContractError> {
let output = response.into_secret(expected, revision)?;
output.deliver(|protected| protected.with_secret(accept));
# Ok(())
# }
```

## Remote Key Manager

Seven billable operations use `Action::Remote` with independently refreshed
key metadata and one `vault::remote::Call`. Pass raw bytes borrowed from the
exact same `SecretBuffer` objects into the generated fields. Do not submit
Base64 text or reuse plaintext storage as metadata. Use separate buffers
for data and context: associated data is not confidential. The generated writer
encodes once. Associated data, when supplied, must be nonempty and identical
to the independently reviewed context. Store original key ID, rotation and
context with ciphertext. The provider does not echo the original context,
algorithm or rotation in ordinary operation replies; local binding cannot
prove what the server used or prevent a concurrent rotation.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ControlClient, ContractError};
# use cloud_sdk_scaleway::identity::{ProjectId, Region};
# use cloud_sdk_scaleway::wire::scalar::Timestamp;
# use cloud_sdk_scaleway::control::vault::key;
# fn stage<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
#     now: Timestamp, observed: key::Snapshot<'_>, bytes: &mut [u8],
#     binding: &mut [u8],
# ) -> Result<(), ContractError> {
use cloud_sdk_sanitization::SecretBuffer;
use cloud_sdk_scaleway::control::{Intent, vault::{Action, remote::{Call, Payload}}};
use cloud_sdk_scaleway::control::key_manager::v1alpha1::api::Encrypt;

let data = SecretBuffer::new(bytes);
let context = SecretBuffer::new(binding);
let request = Encrypt::request(observed.id.as_str(), data.as_slice())?
    .with(Encrypt::ASSOCIATED_DATA, context.as_slice())?;
let payload = Payload { data: &data, associated: Some(&context) };
let action = Action::Remote(observed, Call::Encrypt(payload));
let intent = Intent::default().sensitive().vault(project, region, now, &action);
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

- `Encrypt` and `Decrypt` accept encryption keys; only symmetric encryption
  supports associated data. Maximum plaintext 65,535 bytes, ciphertext
  131,071. Use `into_ciphertext(id)` or `into_decryption(id)`. The latter
  preserves both the one-time plaintext and optional rotated ciphertext.
- `WrapKey` and `UnwrapKey` use encapsulation keys only. Maximum 2048 bytes
  in clear form and 4096 wrapped. Use `into_ciphertext(id)` or
  `into_unwrapped_key(id)`. Associated data has a local cap of 4096 bytes.
- `GenerateDataKey` requires `aes_256_gcm` and an explicit
  `without_plaintext` boolean. Use `Release::CiphertextOnly` with `true`
  or `Release::WithPlaintext` with `false`. A mismatched response is
  rejected. `into_data_key(id, release)` returns protected ciphertext and
  only the authorized 32-byte plaintext, if requested. The service does
  not store the generated key. Persist only the encrypted form.
- `Sign` and `Verify` accept one input mode. ECDSA and RSA take an existing
  digest of the documented length (48 bytes for P-384, 32 otherwise).
  ML-DSA takes 1 through 4096 original message bytes or, for signing only,
  a caller-supplied 64-byte external representative. Verify with the
  original message. The legacy ML-DSA digest mode is not admitted. Treat
  signatures as opaque bytes (local cap 8192); use `into_signature(id)`.
  A completed HTTP request does not authenticate a signature. Only
  `Ok(Verification::Valid)` is positive.

```rust
# use cloud_sdk_scaleway::control::{ControlResponse, key_manager::v1alpha1::api::Verify};
# use cloud_sdk_scaleway::identity::ResourceId;
# fn verified(response: ControlResponse<Verify>, expected: ResourceId<'_>) -> bool {
use cloud_sdk_scaleway::control::vault::remote::Verification;
matches!(response.into_verification(expected), Ok(Verification::Valid))
# }
```

## Storage and trust

The typed wire model uses the [protected storage](SCALEWAY_CREDENTIALS.md)
of the provider: `SecretBuffer` for guarded input, `SecretString` inside
the checked JSON decoder, `SecretBoxBytes` for bounded binary output and
`OneTimeSecret` for a single ownership transfer of plaintext. Raw values
are opaque, not necessarily UTF-8. Never interpret a secret's declared
type as proof of its syntax, safety or authenticity. Validate application
formats and any checksums independently in a trusted recipient.

The consuming methods recheck identity, allocate fallibly and decode into
clearing storage. Allocation or decoding failure can follow a completed
operation. Generic `ControlResponse::data` still has scoped, redacted
`Observed` fields before consumption. These are sensitive too. Consuming
the response prevents a second handoff of the same owner, not copies made
by the application or its transport. Always clear such copies. Do not log
sensitive callbacks or rely on process termination for erasure. No
cryptographic primitive, certificate validation, digest calculation or
local FIPS certification is provided here.
