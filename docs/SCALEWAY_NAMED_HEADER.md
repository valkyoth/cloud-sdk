# Protected Named-Header Transport

The [Scaleway authentication contract](https://www.scaleway.com/en/developers/api/#how-to-authenticate)
places the secret part of the API key directly in `X-Auth-Token`. Do not
send the access key, add a scheme prefix, or set `Authorization`. HTTP field
names are [case-insensitive](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.1);
the HTTP/1 engine emits lowercase names and preserves the exact token bytes.

## Provider integration

Use the existing `cloud-sdk-reqwest` feature for the execution mode:
`blocking-rustls`, `blocking-rustls-webpki-roots`, or `async-rustls`.
Defaults remain transport-free. Both modules export the same credential types.
The following is the adapter part of a provider-owned bridge; the provider
supplies the validated IDs, token, endpoint policy, user agent and deadlines.

```rust
use cloud_sdk_reqwest::blocking::{
    BlockingNamedHeaderClient, BlockingNamedHeaderClientBuilder, NamedHeaderCredential,
    NamedHeaderCredentialScope, NamedHeaderToken, HttpsEndpoint, RequestTimeouts, UserAgent,
};
use cloud_sdk_reqwest::asynchronous::{AsyncNamedHeaderClient, AsyncNamedHeaderClientBuilder};

fn clients(
    provider: cloud_sdk::ProviderId, service: cloud_sdk::ServiceId,
    endpoint: HttpsEndpoint, source: cloud_sdk_sanitization::SecretBuffer<'_>,
    blocking_agent: UserAgent, async_agent: UserAgent, timeouts: RequestTimeouts,
) -> Result<(BlockingNamedHeaderClient, AsyncNamedHeaderClient), Box<dyn std::error::Error>> {
    let token = NamedHeaderToken::from_secret_buffer(source)?;
    let scope = NamedHeaderCredentialScope::new(provider, service, endpoint.clone());
    let credential = NamedHeaderCredential::new("X-Auth-Token", token, scope)?;
    let blocking = BlockingNamedHeaderClientBuilder::new(
        endpoint.clone(), credential.clone(), blocking_agent, timeouts,
    ).build()?;
    let asynchronous = AsyncNamedHeaderClientBuilder::new(
        endpoint, credential, async_agent, timeouts,
    ).build()?;
    Ok((blocking, asynchronous))
}
```

- Derive the official control-plane endpoint with `HttpsEndpoint::new_with_policy`
  and a provider-owned fixed HTTPS identity: `api.scaleway.com`, effective port
  443, base path `/`. Do not take the authority or field name from request data.
  Custom endpoint trust is a separate, explicit operator decision. Numeric HTTP
  loopback is available only in the adapter's own unit tests.
- Build the provider's `PreparedRequest` **without** the credential field.
  Require the exact provider, service and endpoint in its
  `AuthenticationScopePolicy`. Match any `try_with_audience`,
  `try_with_account` and `try_with_tenant` bindings explicitly. A shared
  authority does not make different service IDs interchangeable.
- Provider code should construct the concrete named-header client itself. If
  accepting a prebuilt one, check
  `client.credential().header_name().eq_ignore_ascii_case("X-Auth-Token")`.
  The generic authenticated transport traits do not encode a credential family.
  Keep the control-plane client distinct from Bearer, Basic and signed clients.
- Use `prepared.execute_blocking(&blocking, body, headers)`,
  `prepared.execute_async(&asynchronous, body, headers).await` or
  `prepared.execute_local_async(&asynchronous, body, headers).await`. Keep
  blocking work off the Tokio runtime. Both async modes require Tokio.
  Decode the checked response through its scoped accessors. The normal
  execution-permit and checked-response rules still apply.

## Ownership and rotation

`NamedHeaderToken::from_mut_bytes` and `from_secret_buffer` wipe the complete
source on success and failure. Inside a protected access callback,
`NamedHeaderToken::from_bytes` copies directly into sanitization-owned
storage and leaves the borrowed source to its owner. No ordinary owned
secret string, formatting step or public token accessor is needed.

Only static extension names with hyphen-separated ASCII alphanumeric
segments, first segment `X` and last segment `Token` or `Key`, are admitted.
Values are 1 to `MAX_NAMED_HEADER_TOKEN_BYTES` (1,024) visible ASCII bytes,
excluding whitespace and commas. Apply narrower product validation before
ingestion. The credential consumes one field within the core count and byte
limits. A conflicting caller field, including mixed-case and underscore
aliases, fails before I/O. The original prepared request remains unchanged.

The credential and client are cloneable. Call
`credential.rotate_token(NamedHeaderToken::from_mut_bytes(replacement)?)?`
to replace only the token. All handles share the new generation.
Rejection leaves the active token unchanged. Rotation is unconditional, not
a refresh compare-and-swap. Serialize competing external refresh work in
the provider and keep expiry, revocation and operation-specific generation
admission there. An observed `credential.snapshot()?.generation()` is not
an execution permit or a promise about a later send.

Each dispatch validates scope before taking a snapshot. Async dispatch
starts when polled. No lock spans I/O or an await. In-flight requests keep
their original generation. Public snapshots also keep that allocation
alive; drop them promptly. The last owner wipes retired bytes through
`cloud-sdk-sanitization`. The raw engine separately owns a sensitive,
cleanup-backed wire field. Hyper, TLS, OS and peer copies are outside the
adapter's erasure guarantee. Do not enable sensitive wire logging.

There is one attempt, no challenge handling, no scheme fallback and no
redirect following. A 3xx or 401 is not a successful checked read. Scope
and injection failures are `NotSent`; transport failures retain the raw
delivery classification. Cancelling a polled attempt clears staged response
storage but does not establish non-delivery or justify a retry.

## Offline evidence

Run `cargo test --locked --offline -p cloud-sdk-reqwest --all-features named_header`.
The tests use synthetic credentials, local listeners and prepared reads,
including overlapping generations, cross-thread Send and local dispatch,
timeouts, cancellation and redirect refusal. They do not prove live TLS,
IAM permissions or provider operation coverage.
