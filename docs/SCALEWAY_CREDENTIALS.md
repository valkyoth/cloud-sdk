# Scaleway credentials and secret lifecycle

The `cloud_sdk_scaleway::credentials` module requires `alloc`. It owns local
credential material, not acquisition, discovery, network I/O or remote revocation.
It uses the SDK's authentication policy, caller clock, owned attempt state and
exclusive dispatch guard. It does not construct an HTTP header or a signature.

## Choosing a family

| Protected type | Intended use | Local input contract |
| --- | --- | --- |
| `XAuthToken` | [Scaleway API authentication](https://www.scaleway.com/en/developers/api#how-to-authenticate) | Raw secret key, no header or scheme |
| `BearerToken` | [Generative APIs](https://www.scaleway.com/en/docs/generative-apis/api-cli/using-generative-apis/) | Token only, no `Bearer ` prefix |
| `AccessKeyPair` | Signing, including [regional Queues credentials](https://www.scaleway.com/en/docs/queues/quickstart/) | Separate identifier and secret, protected and replaced together |
| `ProductToken` | Product-issued tokens such as [Cockpit ingestion tokens](https://www.scaleway.com/en/docs/cockpit/reference-content/understanding-cockpit-usage/) | Raw token for the specific product and audience |
| `OneTimeSecret` | A one-time issuance output, e.g. [IAM secret key creation](https://www.scaleway.com/en/developers/api/iam) | One nonempty binary field, not itself dispatchable |

These are different Rust types even when their bytes could be identical.
The three single-token types accept 1 to 4096 bytes: ASCII letters, digits,
`-._~+/` followed by optional trailing `=` padding. This is the bearer
[token alphabet](https://www.rfc-editor.org/rfc/rfc6750#section-2.1) and a
conservative local profile for the other header tokens. No whitespace,
scheme stripping, decoding or normalization. Access identifiers accept
1 to `MAX_SIGNING_KEY_ID_BYTES` (256) ASCII letters, digits or `-._`; signing
secrets accept 1 to 4096 visible ASCII bytes. One-time outputs allow up to
65,536 bytes. These are storage limits, not provider guarantees. Apply each
operation's narrower syntax, transport bounds and issuer policy separately.

## Public lifecycle

This example uses only fixture bytes and performs no I/O. In an application
read directly into guarded storage. Supply the actual monotonic clock at
each step; do not cache the time from an earlier request.

```rust
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp, ScopeValue};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use cloud_sdk_scaleway::credentials::{
    CredentialScope, Credentials, OneTimeSecret, XAuthToken,
};

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let origin = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
    let service = cloud_sdk::service_id!("account");
    let audience = ScopeValue::new("control-plane")?;
    let assigned = CredentialScope::new(service, origin, audience)?;
    let mut field = *b"local-fixture";
    let output = OneTimeSecret::from_mut_bytes(&mut field)?;
    let token = output.deliver(XAuthToken::from_protected)?;
    assert!(field.iter().all(|byte| *byte == 0));

    let at = CredentialTimestamp::from_seconds;
    let lifetime = CredentialLifetime::from_expires_in(at(10), 80, 10)?;
    let mut owner = Credentials::new(assigned, token, Some(lifetime), at(10))?;
    let request = CredentialScope::new(service, origin, audience)?;
    let pending = owner.snapshot(request, at(11))?;
    let dispatch = pending.reserve_dispatch(request, at(12))?;
    dispatch.complete(); // Explicitly classified as not sent in this example.

    let mut next = *b"next-fixture";
    let replacement = XAuthToken::from_mut_bytes(&mut next)?;
    let renewed = CredentialLifetime::from_expires_in(at(80), 80, 10)?;
    owner.rotate_if_current(&pending, replacement, Some(renewed), at(80))?;
    assert!(pending.revoke().is_err()); // This snapshot is stale.
    owner.revoke()?;
    assert!(owner.snapshot(request, at(81)).is_err());
    Ok(())
}
```

## Provider integration

1. Derive the assigned scope from trusted configuration. Derive the request
   scope independently from the reviewed operation and the actual bound
   transport. Never accept a response URL as authorization. This module
   requires HTTPS but does not choose official hosts or admit custom ones.
2. Use the same typed service and explicit audience conventions on both
   sides. Include the region, issuer and data source where the authority
   alone cannot distinguish them. Bind project with `with_project` (neutral
   tenant) and organization with `with_organization` (account), or use
   `Destination::authentication(...).credential_scope()`. An omitted
   binding is forbidden, never a wildcard. Use `authentication_scope()` on
   the assignment and `authentication_policy()` on the prepared operation.
3. Use a concrete family in each client, e.g. `Credentials<'_, XAuthToken>`.
   Take a snapshot before queuing work. Reserve dispatch against the actual
   scope immediately before preparation. Only one dispatch per generation
   is admitted. Another dispatch, rotation or out-of-band revocation returns
   `CredentialAttemptError::DispatchBusy`; no automatic retry is performed.
4. Prepare exactly once with fresh time. For a provider-internal
   `CredentialDispatch<'_, XAuthToken>`, where `install_sensitive` is the
   trusted adapter's synchronous constructor accepting `&[u8]`, the expression
   is `dispatch.with_material(now, |token| token.with_token(install_sensitive))`.
   The same pattern works for the other token families; use
   `dispatch.with_material(now, |pair| pair.with_keys(sign))` for a signer
   accepting access and secret slices, in that order. These inner callbacks
   are crate-private. Public code sees opaque types only. Neither callback
   returns a borrow of the input. Process any inner adapter error separately.
5. Hold the guard across I/O and response classification in all execution
   modes. Call `dispatch.reject()?` for a classified authentication rejection.
   Call `dispatch.complete()` for success, a classified non-authentication
   failure, or a known not-sent outcome, including a failed preparation.
   Dropping an unclassified guard rejects the generation, including async
   cancellation. Preserve delivery phase separately; this is not a retry rule.

The adapter must create only a protected, sensitive, request-scoped header
or signing result. Do not retain an independently usable copy after the guard
is released or bypass admission through a cached authenticated client. Shared
connection pools must not turn a retired credential into a current one.
See the [authentication policy](AUTHENTICATION_POLICY.md) and
[dispatch tests](../crates/cloud-sdk-scaleway/src/credentials/tests/dispatch.rs).

## Expiry and rotation

Use one trusted monotonic clock in seconds. Convert a known provider deadline
to a conservative remaining duration at acquisition, accounting for skew and
elapsed time. Do not treat a Unix timestamp as a duration. `None` explicitly
selects static mode; do not use it as a fallback for an invalid expiry.
`CredentialLifetime::from_expires_in` validates the duration, refresh lead and
overflow. The refresh window is advisory for dispatch until exclusive expiry.
No clock is acquired, and expiry cannot recall an already submitted request.

Creation, snapshot, reservation and preparation check time. The shared
elapsed-seconds record for an expiring generation rejects regressions, even
between clones, and saturates at expiry. Concurrent observations delivered
out of order can therefore fail closed. `status()` reports lockout, not
freshness. Check `lifetime()` to schedule external refresh.

One writer owns rotation. Use `rotate_if_current` with the original snapshot
for delayed replacements while the original is open and unexpired. The
neutral state checks lineage as well as the generation. Use `rotate` for an
explicit replacement, including recovery after rejection or expiry.
Scope, family and lifetime mode cannot change. Previously
issued snapshots become stale. A delayed rejection must use the old
snapshot's `revoke`, not the current owner's `revoke`. No local action
deletes a remote key, affects another independently constructed owner,
verifies issuer claims or proves IAM permissions.

## Copies and cleanup

- `from_mut_bytes` wraps each entire supplied slice in a
  `cloud_sdk_sanitization::SecretBuffer`. Both key-pair guards exist before
  either input is checked. Guards clear on success, error or unwind. Only
  the supplied slices are covered, not spare caller capacity. Use
  `from_secret_buffer` or `from_secret_buffers` if already guarded.
- The mutable-input path makes one bounded, fallibly allocated
  `SecretBoxBytes` copy per field. `from_protected` moves protected storage
  directly, including from `OneTimeSecret::deliver`. Delivery consumes the
  wrapper, not the recipient's ability to copy the value. Dropping an
  unclaimed output clears its storage. The recipient owns any later copies.
- Material cannot be cloned, formatted as plaintext or serialized. Diagnostics
  contain no input. Snapshots only clone an `Arc`; they do not copy material.
  Generation and neutral lineage bookkeeping use ordinary `Arc` allocation
  and can abort on allocator exhaustion. Snapshot and guard creation do not
  allocate. The `alloc` target must support pointer and 32-bit atomics.
- Rotation, expiry and revocation prevent new use of old material, not
  immediate memory erasure. Dropping the owner alone does not revoke a live
  snapshot. To retire it, close admission, account for any busy dispatch,
  revoke the generation and release the owner and all snapshots. The last
  reference releases the protected allocations; their drop clears capacity.
- The guarantees exclude application or transport copies, the original
  response body outside a guarded field, TLS/kernel buffers, swap, dumps,
  intentional leaks, aborts and remote systems. There is no background wiping
  or renewal task.

## Offline verification

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --features alloc
cargo test --locked --offline -p cloud-sdk-scaleway --all-features
cargo clippy --locked --offline -p cloud-sdk-scaleway --all-features --all-targets -- -D warnings
cargo fmt -p cloud-sdk-scaleway --check
```

The tests exercise the local lifecycle, including a threaded consumer
doctest. They do not establish live authorization, transport header behavior
or signing interoperability.
