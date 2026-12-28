# Scaleway IAM identities and SSH keys

**Pre-GA, global, v1alpha1.** Enable `control`. The 35 identity operations
are in `cloud_sdk_scaleway::control::iam::v1alpha1::api`. Their versioned
contract is pinned to the [IAM API](https://www.scaleway.com/en/developers/api/iam/).
Do not assume stability across versions or infer permissions from the API name.

## Preparation

Use an organization-scoped `ControlClient` for users, connections, groups
and applications. Set the exact `ORGANIZATION_ID` on each list. SSH inventory
can also use an organization/project pair with an explicit `PROJECT_ID`;
key mutations require the pair. Pagination uses the operation's `PAGE` and
`PAGE_SIZE` (1 through 100 for size). Feed the actual returned count and
total to the same selection's page controller. No link is followed.

With `client` already bound to the reviewed organization, `org` an
`OrganizationId`, and `group` and `user` independently observed `ResourceId`s:

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{OrganizationId, ResourceId};
# fn prepare_add<'a, T: BoundTransport>(
#     client: &ControlClient<'_, T>, org: OrganizationId<'a>,
#     group: ResourceId<'a>, user: ResourceId<'a>,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{IamChange, IamPrincipal, Intent};
use cloud_sdk_scaleway::control::iam::v1alpha1::api::AddGroupMember;

let request = AddGroupMember::request(group.as_str())?
    .with(AddGroupMember::USER_ID, user.as_str())?;
let intent = Intent::default().sensitive()
    .iam_change(org, IamChange::AddMember(group, IamPrincipal::User(user)));
let prepared = client.prepare(&request, intent)?;
# let _ = prepared;
# Ok(())
# }
```

Use `sensitive()` to opt into protected operations. For mutations, additionally
confirm the appropriate `IamChange`. Select the variant only after checking
the current account, permissions, managed/protected flags and dependencies.
Never derive confirmation from untrusted input. A user ID is not a root user
ID, an application or a group ID. UUID-only routes cannot prove ownership
before dispatch. Verify that binding with a fresh read and independent review;
the SDK checks returned identities where the response provides them.

Inspect the *whole* prepared request privately, including name, tags, flags
and any secrets. Call `review(decision, &mut storage)` with a bounded permit,
then `authorize(now)` and exactly one of `execute_blocking`, `execute_async`
or `execute_local_async`. A change acknowledgement cannot replace a destructive
permit or confer server permissions. Protect the last working administrator
and recovery route before lock, deletion, password, MFA or access changes.

## Membership and credentials

- `AddMember` and `RemoveMember` bind a single typed principal. `AddMembers`
  preserves existing memberships. `ReplaceMembers` replaces both populations;
  pass both exact reviewed slices in request order. `ClearMembers` alone admits
  two empty replacement arrays. An omitted or empty addition is not a clear.
  Lists of reviewed UUIDs are distinct per principal kind and capped locally
  at 1,000 per array. Responses may reorder IDs but must prove the requested
  postcondition. Verify unchanged prior members separately after additions.
- `InviteGuest` and `CreateMember` are distinct. Review the member address,
  optional login, onboarding and password mail choices. See the
  [member lifecycle](https://www.scaleway.com/en/docs/iam/principals/manage-members/).
  Check access dependencies before removing a user: direct grants and API keys
  can be affected. Treat connection tokens, OTP seeds and recovery codes as
  one-time. Inspect typed protected fields only inside `Observed::inspect`.
  Drop the decoded owner promptly; caller inputs, callback copies and logs
  are the caller's responsibility. Never print `Prepared::inspect` arguments.
- HTTP success is not a complete batch receipt. `CallError::Decode` can
  accompany `Delivery::Checked`. Missing members, stale targets, duplicate
  results or unwanted wider membership require a fresh read, reconciliation
  and a **new** decision, never replay. The API offers no client-side
  compare-and-swap guarantee. Do not retry lost one-time results.

For policies, API keys, federation and security settings, see the
[IAM security guide](SCALEWAY_IAM_SECURITY.md).

## Public keys

Parse a single public line with `SshPublicKey::parse(line)?`, check
`algorithm()` against your policy, use `key.registration(name, project)?`,
and approve `IamChange::CreateSshKey(project, key)`. The reviewed key must
match byte-for-byte. `UpdateSshKey(project, id, Some(true))` disables;
`Some(false)` enables and `None` permits a rename only.

The local profile accepts at most 65,000 bytes, a 1,000-character name,
canonical base64 and matching length-prefixed algorithm fields. It recognizes
[Ed25519](https://www.rfc-editor.org/rfc/rfc8709#section-4),
[RSA and legacy DSS](https://www.rfc-editor.org/rfc/rfc4253#section-6.6)
and [NIST ECDSA](https://www.rfc-editor.org/rfc/rfc5656#section-3.1)
with uncompressed points. RSA is restricted to 2,048-16,384 bits and a
bounded exponent. This is syntax validation, not cryptographic validation,
proof of possession or a recommendation to provision legacy algorithms.
No private key, console session or key-generation operation is needed.
