# Scaleway finite data transfers

`cloud_sdk_scaleway::transfer` connects [destinations](SCALEWAY_ENDPOINTS.md),
[credential generations](SCALEWAY_CREDENTIALS.md) and optional
[signing](SCALEWAY_SIGNING.md) to the
[neutral prepared transfer executors](../crates/cloud-sdk-reqwest/TRANSFERS.md).
Enable `alloc` for the provider boundary and `sigv4` for signatures. Neither
requires a runtime or `std`. The native HTTPS clients are optional.

This is a **single attempt**, not an operation catalog or a grant. Product code
owns operation selection, resource authorization, body and query semantics,
challenge handling and cost approval. A request requiring separate provider
authorization evidence is refused. No redirect, retry, credential fallback,
ambient discovery, URL following or implicit challenge replay is performed.

## Registry handoff

The [module example](../crates/cloud-sdk-scaleway/src/transfer.rs) builds a
complete read-only request offline. These excerpts show where the registry
layer integrates. First validate the issuer, service, namespace, repository,
actions and expiry against trusted configuration. Construct the assignment
from that configuration, **not** from a challenge URL or the target request:

```rust
use cloud_sdk_scaleway::{
    credentials::{BearerToken, Credentials},
    endpoint::Destination,
    identity::{ProjectId, Region, ResourceName},
};
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};

fn issued(
    project: ProjectId<'_>, region: Region, namespace: ResourceName<'_>,
    issued_token: &mut [u8], lifetime: CredentialLifetime, issued_at: CredentialTimestamp,
) -> Result<(), Box<dyn core::error::Error>> {
let assigned = Destination::registry(project, region, namespace)?;
let mut assignment = [0; 512];
let scope = assigned.authentication(&mut assignment)?.credential_scope()?;
let material = BearerToken::from_mut_bytes(issued_token)?;
let owner = Credentials::new(scope, material, Some(lifetime), issued_at)?;
# let _ = owner;
# Ok(())
# }
```

Keep the assignment buffer alive with the owner. For each authorized operation,
derive the exact route separately. Build the prepared request with
`bound.target()`, `ProviderService::new(SCALEWAY_PROVIDER_ID, destination.service(),
destination.policy())`, `destination.authentication(&mut audience)?.policy()`
using a separate buffer, and a stable operation ID. Use the actual product's
response limits and success codes. Read-only metadata uses `RequestSemantics::Safe`.

```rust
use cloud_sdk::{authentication::CredentialTimestamp, operation::PreparedRequest,
    transport::{RequestTarget, StreamPolicy, BlockingTransferExecutor, BlockingStreamSink, StreamOutcome}};
use cloud_sdk_scaleway::{
    credentials::{BearerToken, Credentials}, endpoint::Destination, transfer::{DataTransfer, TransferAuth},
};
fn run<T: BlockingTransferExecutor, D: BlockingStreamSink>(
    destination: Destination<'_>, owner: &Credentials<'_, BearerToken>, now: CredentialTimestamp,
    target: RequestTarget<'_>, prepared: PreparedRequest<'_>, policy: StreamPolicy,
    client: &T, sink: &mut D,
    scratch: &mut [u8], outcome: &mut StreamOutcome,
) -> Result<Result<cloud_sdk::transport::StreamCompletion,
    cloud_sdk_scaleway::transfer::DownloadFailure<T::Error, D::Error>>, Box<dyn core::error::Error>> {
let bound = destination.bind(target)?;
let mut assignment = [0; 512];
let scope = destination.authentication(&mut assignment)?.credential_scope()?;
let snapshot = owner.snapshot(scope, now)?;
let call = DataTransfer::new(
    bound, prepared, policy, TransferAuth::registry_bearer(&snapshot),
)?;
Ok(call.download_blocking(client, now, sink, scratch, outcome))
}
```

The registry destination scopes a namespace, **not** the token's individual
repository and action grants. Check those in the registry layer before every
call. Use a separate bounded raw request with an explicit header policy for
challenge discovery or token exchange. A rejected transfer retains its status,
not a challenge response body. Never treat a server-provided realm, redirect
or upload location as authority to forward a credential. Do not retry an
upload after a challenge. Reconcile any possible side effects first.

## Credentials

| Constructor on `TransferAuth` | Snapshot material | Admitted route and encoding |
| --- | --- | --- |
| `registry_bearer(&snapshot)` | `BearerToken` | Registry, issued Bearer |
| `registry_basic(&snapshot)` | `ProductToken` | Registry, explicitly assigned login password, Basic with username `nologin` |
| `generative(&snapshot)` | `BearerToken` | Generative GET/POST, project mode bound, Bearer |
| `cockpit(&snapshot, mode)` | `ProductToken` | Cockpit GET/POST, data source bound, `CockpitAuth::Token` (X-Token), `Bearer` or `Basic` |
| `sigv4(&snapshot, utc)` | `AccessKeyPair` | S3 GET/POST/PUT or SQS/SNS GET/POST, C9 header signature |
| `sigv4_stream(&snapshot, utc, variant, chunk_size)` | `AccessKeyPair` | Explicit S3 aws-chunked PUT only |

These are transport envelopes, not claims that a product supports every
combination. See Scaleway's [registry login](https://www.scaleway.com/en/docs/container-registry/quickstart/)
and [Cockpit header alternatives](https://www.scaleway.com/en/docs/cockpit/troubleshooting/pusher-does-not-support-custom-http-headers/).
Basic uses `base64_ng::STANDARD` on `nologin:` followed by the password.
Control-plane `XAuthToken` is never accepted. Do not reassign control-plane
material or infer a new credential family from a response.

The prepared operation must match the bound target, provider, service,
endpoint policy and authentication policy. The stored credential must match
the exact HTTPS origin including effective port and base path, service,
audience, project and presence or absence of organization. Audience includes
the destination-specific routing selectors. Custom token origins require an
independently matching assignment. The signer enforces its own official-host
policy. The adapter identity is checked before reservation, at handoff and by
the adapter. Only supply **trusted** executors; they receive the final header.

Use fresh monotonic `CredentialTimestamp` values and observe signing
`UnixTime` at the same instant. Dispatch immediately; do not queue an unpolled
future with stale clock values. One dispatch exclusively reserves a generation.
Expiry, rollback, rotation, revocation and concurrent use fail closed.
Rotation does not update an existing snapshot.

## Execution

For example, build the blocking raw client for a separately configured
Paris registry destination. Construction does not issue a request:

```rust
use cloud_sdk_reqwest::blocking::{
    HttpsEndpoint, RawBlockingClientBuilder, RequestTimeouts, UserAgent,
};
use core::time::Duration;

fn build(destination: cloud_sdk_scaleway::endpoint::Destination<'_>)
    -> Result<(), Box<dyn core::error::Error>> {
let endpoint = HttpsEndpoint::new_with_policy("https://rg.fr-par.scw.cloud", destination.policy())?;
let timeouts = RequestTimeouts::new(Duration::from_secs(30), Duration::from_secs(5))?;
let client = RawBlockingClientBuilder::new(
    endpoint, UserAgent::new("cloud-sdk-scaleway/1")?, timeouts,
).build()?;
# let _ = client;
# Ok(())
# }
```

Use `asynchronous::RawAsyncClientBuilder` with the same arguments for both
asynchronous modes. Native features are `blocking-rustls` and `async-rustls`.
All methods consume `DataTransfer`. Use one row per attempt; await the last
two columns. Local sources and sinks need not be `Send`.

| Operation | Blocking | Send | Local |
| --- | --- | --- | --- |
| External source | `upload_blocking` | `upload_async` | `upload_local` |
| Prepared bytes | `upload_body_blocking` | `upload_body_async` | `upload_body_local` |
| Transactional sink | `download_blocking` | `download_async` | `download_local` |

```rust
use cloud_sdk::{authentication::CredentialTimestamp,
    transport::{AsyncTransferExecutor, LocalTransferExecutor, AsyncStreamSource, ResponseBuffer}};
use cloud_sdk_scaleway::transfer::DataTransfer;
use cloud_sdk::operation::CheckedResponseGuard;
use cloud_sdk_scaleway::transfer::UploadFailure;
async fn upload<'b, T: AsyncTransferExecutor>(
    call: DataTransfer<'_>, client: &T,
    now: CredentialTimestamp, source: &mut (impl AsyncStreamSource + Send), scratch: &mut [u8],
    response: ResponseBuffer<'b>,
) -> Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>> {
    call.upload_async(client, now, source, scratch, response).await
}
// For a separate, immutable prepared request (including either signing mode):
async fn prepared<'b, T: LocalTransferExecutor>(
    call: DataTransfer<'_>, client: &T, now: CredentialTimestamp,
    scratch: &mut [u8], response: ResponseBuffer<'b>,
) -> Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>> {
    call.upload_body_local(client, now, scratch, response).await
}
```

- Uploads require PUT, POST or PATCH, Content-Type, `FiniteUpload`, `Direct`
  and nonzero `Declared(n)`. Only an empty, token-authenticated prepared body
  can use an external source. Otherwise the immutable body must contain
  exactly n bytes. Pass a `ResponseBuffer` **by value**; success returns a
  `CheckedResponseGuard` after the prepared raw and operation policies.
- Signed uploads cannot substitute a source. The signer owns the body and
  produces the authorization and companion fields. For `sigv4_stream`, declare
  the decoded size but budget for the complete encoded stream including the
  terminal chunk and any signed trailer. The adapter's Host and Content-Length
  must agree with signed values. No presigned URL or unsigned fallback.
- Downloads require a bodyless full GET, `FiniteDownload`, `Transactional`,
  `RequestIdPolicy::Discard`, HTTP 200 success and a stream byte cap no larger
  than the response limit. Both buffered success media policies must be
  `Optional`; their media lists apply to buffered responses only.
  Use `Declared(n)` or `ExecutorOwned` for optional
  bodies. Required bodies need a positive declared length. The native adapter
  requires identity coding and explicit length or chunked framing. No range
  assembly, event streams, response header retention or media decoding.
  Do not use this path for operations requiring response media or metadata
  validation. Verify product-specific length and digest inside the sink before
  publishing atomically. A failed or cancelled attempt aborts the sink.

## Failures and cleanup

`DataError` describes local binding failures. Execution returns
`UploadFailure` or `DownloadFailure` with delivery phase, any observed status
and a `TransferFailure` cause (admission, execution or response policy).
Not-sent failures release the reservation. HTTP 401/403 rejects the generation;
other final statuses complete it. Unknown delivery without a classified
response or cancellation during dispatch rejects it. Dropping an unpolled
future does not reserve credentials. A failure is never replay permission.

Pass mutable token input to C7's sanitizing constructors. The transfer uses
protected scratch for token encoding, Basic plaintext and stream chunks.
The neutral 1024-byte field limit includes scheme and Base64 expansion;
oversize values fail before I/O, never truncate. Caller headers cannot supply
credential aliases, tenant overrides or framing. Keep sources, sink contents,
prepared bodies and additional caller copies protected. Erasure does not
extend to third-party network buffers. Do not log request or response data.

Offline checks: `cargo test --locked --offline -p cloud-sdk-scaleway --all-features`
and `cargo test --locked --offline -p cloud-sdk-scaleway --features alloc --doc transfer`.
The provider tests use synthetic material and trusted in-memory executors;
the neutral transport suite exercises loopback HTTP.
