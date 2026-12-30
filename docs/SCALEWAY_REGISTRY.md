# Scaleway Container Registry: Distribution v2

Enable `cloud-sdk-scaleway/registry` for the `no_std` + `alloc` client.
The feature enables the workspace's no-default-feature `sha2` implementation
for SHA-256 integrity, not a runtime, TLS stack, Docker, credential loader or
container builder. Use an existing bound HTTP adapter. Registry management
(namespaces, images and tags) is a different API.

## Scope of support

The December 28, 2026 `provider-drift/scaleway/protocols/inventory.json`
entry `products.registry` governs support. Only its seven `owner: 29`,
`status: push-pull` rows are admitted. The endpoint numbers refer to the
[OCI Distribution 1.1.1 table](https://github.com/opencontainers/distribution-spec/blob/v1.1.1/spec.md#endpoints)
(wire reference, not a Scaleway conformance claim).

| Row | Method and path | Client method | Required status and result |
| --- | --- | --- | --- |
| 1 | GET `/v2/` | `check` | 200, `()` |
| 2 | HEAD `/v2/<name>/blobs/<digest>` | `head_blob` | 200, `Metadata` |
| 2 | GET same | `get_blob` / `get_exact_blob` | 200, verified `BlobData` |
| 3 | HEAD `/v2/<name>/manifests/<reference>` | `head_manifest` | 200, `Metadata` |
| 3 | GET same | `get_manifest` | 200, checked `Manifest` or index |
| 4a | POST `/v2/<name>/blobs/uploads/` | `start_upload` | 202, `Upload` |
| 5 | PATCH validated session | `append_chunk` / `append_stream` | 202, successor `Upload` |
| 6 | PUT session plus digest | `finish_upload` / `finish_stream` | 201, published `Blob` |
| 7 | PUT `/v2/<name>/manifests/<reference>` | `put_manifest` | 201, published document's `Blob` |

There is no Distribution DELETE, catalog or tag listing, mount, single-POST
upload, referrers query, upload-status probe, implicit cleanup or arbitrary
request method. A new upstream table row cannot enable an operation.

## Select a repository

```rust
use cloud_sdk_scaleway::{
    identity::{ProjectId, Region},
    registry::{Access, Client, Reference, Repository, RequestTimeouts},
};
use core::time::Duration;
# fn pull() -> Result<(), Box<dyn core::error::Error>> {

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let repo = Repository::new(project, Region::FrPar, "team/app")?;
let budgets = RequestTimeouts::new(Duration::from_secs(30), Duration::from_secs(5))?;
let transport = repo.blocking_adapter(budgets)?;
let client = Client::new(repo, &transport)?;
let tag = Reference::tag("release-7")?;
let document = client.get_manifest(tag)?.execute_blocking(Access::anonymous())?;
let pinned = Reference::from(document.content().digest);
# Ok(())
# }
```

This example enables `registry,blocking-rustls`. Use `repo.async_adapter(budgets)`
with `registry,async-rustls` and an application-owned runtime. Neither
constructor makes a request. Without either Rustls feature, supply your own
immutable HTTPS adapter for `repo.destination().identity()`.
Use `execute_async(access).await` for a
Send future or `execute_local_async(access).await` for a local executor,
including one that is not Send. All three execute **one** prepared operation.
Anonymous execution omits Authorization; it does not guarantee public access.
The adapter must implement the corresponding authorized raw executor trait
and classify delivery errors even when the caller uses anonymous access.

- The project is local scope metadata, not a query parameter. The name
  includes the namespace and repository, optionally nested. Lowercase OCI
  components are required; the host, slash and name fit in 255 bytes.
- Paris, Amsterdam and Warsaw use `rg.<region>.scw.cloud`. Milan uses
  `rg.it-mil.scw.eu`. See [endpoint policy](SCALEWAY_ENDPOINTS.md).
  Registry operations do not accept a URL, custom origin or raw query.
- References are 1-128 byte OCI tags or `Digest` values (exactly `sha256:`
  plus 64 lowercase hex characters). A fetched tag is mutable. Its computed
  digest identifies the received bytes, not a trusted publisher. Supply a
  separately trusted digest to verify a pinned read.
- The [pull guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/container-registry/how-to/pull-images.mdx)
  specifies **20 pulls per minute per image**. Coordinate budgets across
  callers. No clock, sleep, automatic throttling or retry is implicit.

## Login and challenges

The [login guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/container-registry/how-to/connect-docker-cli.mdx)
documents Docker login with the username `nologin` and an API secret key.
This is not control-plane X-Auth-Token injection. The client never invokes a
CLI, guesses an auth scheme or obtains a token.

Prefer `Access::basic` for an independently configured Registry password
or `Access::bearer` for a Registry bearer token. No header construction is
necessary. The caller chooses the allowed repository, operation and grant
independently of the request and all challenge metadata. The example uses
an application-owned clock and credential owner; use a lifetime matching
the actual credential and do not invent a fresh expiry for an existing key.

```rust
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};
use cloud_sdk_scaleway::{
    credentials::{Credentials, ProductToken},
    registry::{Access, Client, Operation, Repository},
};
# fn check(client: &Client<'_,cloud_sdk_reqwest::blocking::RawBlockingClient>,
#          configured: Repository<'_>, password: &mut [u8],
#          lifetime: Option<CredentialLifetime>, clock: &(dyn Fn() -> CredentialTimestamp + Sync))
#     -> Result<(), Box<dyn core::error::Error>> {
let password = ProductToken::from_mut_bytes(password)?;
let mut audience = [0; 512];
let scope = configured.destination().authentication(&mut audience)?.credential_scope()?;
let owner = Credentials::new(scope, password, lifetime, clock())?;
let snapshot = owner.snapshot(scope, clock())?;
let login = Access::basic(configured, Operation::Check, &snapshot, clock);
client.check()?.execute_blocking(login)?;
# Ok(())
# }
```

The login is consumed once. Each typed attempt checks the exact repository
and operation, origin, project, namespace, generation and validity before
dispatch. A queued future has no reservation until polled. Cancellation
after reservation, an unknown delivery, HTTP 401 or 403 closes the
generation. The adapter does not refresh, replay or follow a challenge.
Other classified final responses and known non-delivery release the
reservation. Keep the owner across attempts to coordinate rotation;
the SDK checks local evidence, not the grants installed on the server.
The same login forms apply to streamed uploads and verified downloads.

A trusted data-plane credential adapter can hand one already encoded Basic
or Bearer field to `Access::staged(stored_scope, protected_buffer)`. This
accepts the **complete** Authorization value in a `SecretBuffer` of the exact
initialized length. It is not a raw password API. The adapter must have
admitted the correct login family, independent C6 scope, generation, expiry
and intended operation before staging. Do not construct that stored scope
from the outgoing request. The client rechecks the actual transport and
the complete authentication policy before inspecting the field. The staging
copy is wiped on drop, even if an async operation is never polled. Basic
must decode to `nologin:` and a nonempty visible ASCII password. A protected
temporary buffer is used for this check. Bare product or control tokens
are not registry logins.

A 401 can return a diagnostic `Challenge`. Bearer realms must be canonical
same-origin HTTPS URLs without a query; any service and repository scope
must agree with the request. Read challenges cannot request push rights.
Basic accepts a restricted label or same-origin HTTPS realm. Unsupported
or repeated parameters, multiple challenges, redirects and Link headers
fail closed. No challenge or returned URL initiates another request.

The [provider transfer handoff](SCALEWAY_TRANSFERS.md) can also execute a
prepared nonempty PATCH with `TransferAuth::registry_basic` or a finite GET
with `TransferAuth::registry_bearer`. The [offline integration test](../crates/cloud-sdk-scaleway/src/registry/tests/handoff.rs)
checks actual registry requests with protected generations, returned range
and location, and a digest-verifying transactional sink. This lower-level
handoff does not expose a credential to `Access` or perform challenge handling.
It requires the download stream ceiling to fit the prepared response budget.
The product's direct neutral transfer path retains large-layer support;
the 64 MiB buffered response ceiling is not a limit on `Download`.

## Pull content

Manifest GET and HEAD negotiate OCI image manifests and indexes and Docker
schema-2 manifests and lists. GET requires a matching Content-Type; media
parameters are not part of the essence. `Manifest::parse(kind, bytes)` uses
the SDK's duplicate-checking incremental JSON decoder, verifies schema
version 2 and the required descriptor structure, and preserves the exact
bytes for publication. It admits at most 4 MiB, 32 levels and 1,024
descriptors, subject to the neutral decoder's token, field, number and
string bounds. Unknown extensions survive in `as_bytes()` but confer no
authority. No URL from a descriptor, foreign layer, annotation or response
is fetched. A descriptor with alternate URLs is marked `has_urls`.

```rust
use cloud_sdk_scaleway::registry::{Access, DescriptorRole};
# use cloud_sdk_scaleway::registry::{Client, Manifest};
# fn layers(client: &Client<'_, cloud_sdk_reqwest::blocking::RawBlockingClient>,
#     document: &Manifest, mut consume: impl FnMut(&[u8]) -> Result<(), std::io::Error>,
# ) -> Result<(), Box<dyn core::error::Error>> {

for layer in document.descriptors().iter().filter(|d| d.role == DescriptorRole::Layer) {
    // This application deliberately skips layers with alternate URLs.
    if layer.has_urls { continue; }
    let bytes = client.get_exact_blob(layer.content)?.execute_blocking(Access::anonymous())?;
    consume(bytes.as_bytes())?;
}
# Ok(())
# }
```

Check a child index descriptor's `platform()` and `media_type()` before
selecting it. Use a digest reference for a child manifest; do not treat it
as a layer. HEAD reports optional observed size and digest only. GET checks
Content-Length when supplied, hashes the identity-coded bytes and verifies
each supplied digest. Neither blobs nor manifests are decompressed, unpacked
or executed. `BlobData` and `Manifest` clear their owned wire bytes on drop;
caller-made copies remain the caller's responsibility.

`get_blob(digest, max_bytes)` and `get_exact_blob(blob)` use the neutral
buffered ceiling (64 MiB). A call reserves the larger of its success limit
and 16 KiB for errors, plus bounded headers. Returning owned data can require
a second body-sized allocation. For a large layer, use
`Download::new(repo, expected_blob, stream_limits)`:

```rust
use cloud_sdk::transport::StreamOutcome;
use cloud_sdk_scaleway::registry::Download;
# use cloud_sdk_scaleway::registry::{Access, Blob, Repository};
# use cloud_sdk::transport::{BlockingStreamSink, StreamLimits};
# fn retrieve(repo: Repository<'_>, expected_blob: Blob, stream_limits: StreamLimits,
#     transport: cloud_sdk_reqwest::blocking::RawBlockingClient, staged_access: Access<'_>,
#     mut transactional_sink: impl BlockingStreamSink<Error = ()>, mut scratch: [u8; 4096],
# ) -> Result<(), Box<dyn core::error::Error>> {

let download = Download::new(repo, expected_blob, stream_limits)?;
let mut outcome = StreamOutcome::new();
let complete = download.execute_blocking(
    &transport, staged_access, &mut transactional_sink, &mut scratch, &mut outcome,
)?;
# Ok(())
# }
```

The same arguments apply to `execute_async` and `execute_local_async`.
These use the neutral transfer executor, which requires an explicit
registry login. For anonymous reads use the bounded client instead.
Before dispatch the client binds one full GET and the declared length to
the exact destination and independently stored scope. The executor must
enforce HTTPS, identity coding, 200, valid framing, deadlines, no redirects
and no retries. Its streaming interface does not expose response headers:
trust the **independently selected** digest and size, not remote metadata.
Only accepted prefixes are hashed, even with partial writes. The wrapped
sink's commit occurs only after both checks pass. Use a transactional sink
that keeps tentative bytes hidden and can roll them back synchronously.
On rejection or cancellation the sink is aborted and scratch cleared,
including when an async future is dropped before its first poll.

## Push in explicit steps

Prepare the expected digest and size independently. For a small in-memory
blob, `Blob::of(bytes)?` computes both. For large content provide a `Blob`
from a trusted descriptor. Each mutation requires a fresh, explicit
confirmation and access choice. This includes starting a session, each
PATCH, a closing PUT even with an empty body, and manifest publication.
Reads take no cost review.

Use `cloud_sdk_scaleway::cost::CostApproval` for one proposed change.
Review the repository, expected blob or document, tag, chunk and source
before approving. Supply an independently observed positive price and
ceiling in the same currency and scale. The core `PlanCost` constructor
rejects zero or over-budget prices. Do not invent a price to pass the check.
Neither approval nor success proves available funds, IAM permission or
remote state. The SDK does not quote prices or track aggregate spend.

```rust
use cloud_sdk::operation::{
    CurrencyCode, PermitClock, PermitTimestamp, PermitValidity, PlanCost,
};
use cloud_sdk_scaleway::cost::CostApproval;

fn approve<'a>(
    price: u128, ceiling: u128, currency: CurrencyCode, scale: u8,
    issued: PermitTimestamp, expires: PermitTimestamp,
    clock: &'a (dyn PermitClock + Sync),
) -> Result<CostApproval<'a>, Box<dyn core::error::Error>> {
    let cost = PlanCost::new(currency, scale, price, ceiling)?;
    let validity = PermitValidity::new(issued, expires)?;
    Ok(CostApproval::new(cost, validity, clock))
}
```

In the following examples the application's `review` callback knows the
intended repository, data and pricing policy. It must decline unexpected
steps. Each review is consumed, including on cancellation or local failure.

```rust
# use cloud_sdk_scaleway::{cost::CostApproval, registry::{Access, Blob, Client, Error, Operation}};
# fn publish<'a>(client: &Client<'_, cloud_sdk_reqwest::blocking::RawBlockingClient>,
#     expected_blob: Blob, prior_chunks: &[&[u8]], final_bytes: &[u8],
#     start_access: Access<'a>, close_access: Access<'a>,
#     mut next_access: impl FnMut() -> Result<Access<'a>, Error>,
#     mut review: impl FnMut(Operation, usize) -> Result<CostApproval<'a>, Error>,
# ) -> Result<(), Box<dyn core::error::Error>> {
let start = client.start_upload(expected_blob)?;
let cost = review(start.operation(), start.body_len())?;
let mut upload = start.confirm_mutation_and_cost(cost).execute_blocking(start_access)?;
for chunk in prior_chunks {
    let append = client.append_chunk(upload, chunk)?;
    let cost = review(append.operation(), append.body_len())?;
    upload = append.confirm_mutation_and_cost(cost).execute_blocking(next_access()?)?;
}
let close = client.finish_upload(upload, final_bytes)?;
let cost = review(close.operation(), close.body_len())?;
let published = close.confirm_mutation_and_cost(cost).execute_blocking(close_access)?;
assert_eq!(published, expected_blob);
# Ok(())
# }
```

The [push guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/container-registry/how-to/push-images.mdx)
assumes an existing namespace. No namespace is provisioned. The POST has
an empty body. The adapter owns Content-Length and must send zero explicitly
for an empty POST or closing PUT; the provider cannot set framing headers.
Each buffered chunk is capped at `MAX_UPLOAD_CHUNK_BYTES` (8 MiB), and the
whole upload at the neutral `MAX_STREAM_BYTES`. Non-final PATCH bodies must
meet the server's minimum chunk size. The returned `Upload` retains the
highest minimum advertised at creation or by later acknowledgements, even
when the next reply omits it. Check `Upload::minimum_chunk_bytes()` before
choosing a chunk. A minimum above the buffered cap is valid; use
`append_stream` for non-final chunks in that case. Content-Range uses inclusive decimal
offsets. The next offset advances only on a matching 202 and exact Range.
A final PATCH can exhaust the blob, in which case `final_bytes` is empty.
A final nonempty PUT may instead supply the remaining bytes.

For a nonempty, length-delimited source, use the same upload session and
the neutral finite direct-upload executor. Each source supplies **only**
the bytes for the current request and then EOF. A streaming call requires
a typed or staged login, a nonempty scratch buffer and caller-supplied
`StreamLimits`; the 8 MiB buffered cap does not apply.

```rust
# use cloud_sdk_scaleway::{cost::CostApproval, registry::{Access, Client, Error, Operation, Upload}};
# use cloud_sdk::transport::{BlockingStreamSource, StreamLimits, StreamPolicy};
# fn stream<'a>(client: &Client<'a, cloud_sdk_reqwest::blocking::RawBlockingClient>,
#     upload: Upload<'a>, chunk_length: u64, limits: StreamLimits,
#     mut source: impl BlockingStreamSource, mut last_source: impl BlockingStreamSource,
#     append_access: Access<'_>, close_access: Access<'_>, mut scratch: [u8; 4096],
#     mut review: impl FnMut(Operation, StreamPolicy) -> Result<CostApproval<'a>, Error>,
# ) -> Result<(), Box<dyn core::error::Error>> {
let expected = upload.expected();
let append = client.append_stream(upload, chunk_length, &mut source, limits)?;
let cost = review(append.operation(), append.policy())?;
let upload = append.confirm_mutation_and_cost(cost)
    .execute_blocking(append_access, &mut scratch)?;
let close = client.finish_stream(upload, &mut last_source, limits)?;
let cost = review(close.operation(), close.policy())?;
let published = close.confirm_mutation_and_cost(cost)
    .execute_blocking(close_access, &mut scratch)?;
assert_eq!(published, expected);
# Ok(())
# }
```

`finish_stream` derives the exact remaining length. Use `finish_upload(upload,
&[])` instead when there are no bytes left. The source checks the combined
digest before handing over the final chunk and the built-in adapter holds
that chunk until EOF. Earlier chunks can already have reached the server
when the source fails; check delivery state before reconciling. Both async
modes accept the same arguments and wipe scratch on unpolled drop.

Session locations are restricted to the exact repository's upload path and
one canonical non-nil UUID. Only a single optional base64url-style `_state`
is admitted, with optional percent-encoded padding. It may rotate, is
preserved byte-for-byte, never formatted into diagnostics and cleared on
drop. The digest query on close is computed from all chunks, not from the
last one. The final Location must identify the published blob. A manifest
Location must identify its digest or the exact requested reference.

Publish the validated document separately with
`client.put_manifest(reference, &document)?`, then confirm and execute.
No dependencies are uploaded implicitly. Publishing by tag may replace
what existing consumers receive. Publishing by digest requires a local
match before any dispatch.

## Failure and reconciliation

The trusted, nondecreasing Unix-seconds clock is sampled just before the
executor call, not at confirmation or async future construction. The price
review must be valid at that point: `issued_at <= now < expires_at`.
`Error::Cost` is `NotSent`, with no source read or transport attempt.
An unpolled drop never samples the clock. Expiry is not an in-flight
timeout; keep separate transfer limits. A failed write still consumes its
session and approval. Reconcile before making a new decision.

Construction returns a payload-free `Error`. Execution returns `Failure`:
inspect `phase()`, `observed_status()` and `error()`. HTTP rejections may
include the first typed OCI code from a completely validated errors envelope.
Unknown codes are not success. Server messages, details, credentials, query
state and adapter payloads are not included in diagnostics.

Never infer that a failed write was not sent. `PossiblySent`, a dropped
pending future, malformed success, 416, a lost session transition or a
failed response check can require reconciliation. A session is consumed by
each append or close, including local failure. No implicit resume, replay,
status probe or DELETE is attempted. For an uncertain publication, a caller
can explicitly inspect the intended digest or tag by HEAD/GET under a new
read budget. Resolve incomplete uploads through approved operator processes;
dropping a local object clears state, not remote storage.

## Offline verification

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --no-default-features --features registry
cargo clippy --locked --offline -p cloud-sdk-scaleway --features registry --all-targets -- -D warnings
cargo test --locked --offline -p cloud-sdk-reqwest --features blocking-rustls,async-rustls --lib
python3 scripts/check_scaleway_protocol_execution.py
```

The fixture gate compares every successfully decoded SDK operation and
HTTP method with the [reviewed table](../crates/cloud-sdk-scaleway/src/registry/tests/evidence.tsv)
in each execution mode. It checks all nine contract digests against the
source inventory without contacting a registry.

All examples assume caller-owned configuration and explicit application
policy. In-memory provider fixtures and numeric loopback adapter tests use
synthetic headers only. They make no external, provisioning or billable
calls and are not evidence that any
particular remote registry configuration is available. The pinned evidence
digests are recorded in the protocol inventory, including the above three
guides and the Distribution specification.
