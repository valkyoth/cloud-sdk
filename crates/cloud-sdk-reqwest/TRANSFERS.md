
## Prepared finite transfers

Use the raw client for a **single provider-authorized** upload or download.
Import the executor trait from `cloud_sdk::transport`:

| Client | Trait | Upload | Download |
| --- | --- | --- | --- |
| `blocking::RawBlockingClient` | `BlockingTransferExecutor` | `upload_prepared` | `download_prepared` |
| `asynchronous::RawAsyncClient` | `AsyncTransferExecutor` | `upload_prepared` | `download_prepared` |
| `asynchronous::RawAsyncClient` | `LocalTransferExecutor` | `upload_prepared_local` | `download_prepared_local` |

The asynchronous methods return futures. The local methods accept sources
and sinks that are not `Send`. The clients use the same unpooled HTTP/1
engine, bounded DNS resolver, TLS verification, timeouts and response limits
as raw execution. They never follow redirects, negotiate credentials, retry,
or decompress response bodies.

### Provider handoff

1. Select the destination using trusted provider policy. Bind a protected
   credential snapshot to that destination, service, operation, resource and
   expiry. Verify mutation consent and any challenge or signing rules **before**
   creating a transfer. Never derive credential authority from the client,
   an arbitrary URL or a response header.
2. Build the final `TransportRequest` with an empty body slice. Supply the
   origin-form target relative to the configured endpoint base path. Sign
   the **composed** target and effective authority, including any nondefault
   port. The adapter owns Host, User-Agent and upload Content-Length. Include
   any signed companion fields in `RequestHeaders`. Use
   `RequestHeader::sensitive` for session credentials and other secrets.
3. Use `TransferAuthorization::Authorization(value)` for the *complete*
   preformatted field (for example a SigV4 signature, Basic, Bearer, or an
   unprefixed product token). Alternatively use
   `TransferAuthorization::Named { name: "X-Auth-Token", value }` for a
   dedicated token field. No scheme is inferred. The static extension name
   must start with X and end in Token or Key, separated by hyphens; named
   mode accepts no additional credential extensions. The normal header
   bounds apply, including 1024 bytes per field value. The credential and
   automatic `Accept-Encoding: identity` count toward the request budget.
   For an independently approved signed target, use
   `TransferAuthorization::PresignedQuery` **instead of** a header. Only a
   nonempty canonical query is accepted. Verify every required query field,
   resource identifier, signature profile and lifetime before dispatch. No
   authorization header is generated; credential extensions are forbidden.
   The full target is a secret. Do not record URIs or enable wire logging.
4. Bind the request and stream policy with `PreparedTransfer::new`. The
   adapter verifies the HTTPS scheme, normalized host, effective port and
   exact base path before staging credentials or polling the source. HTTP
   metadata clients cannot execute a credentialed transfer.

```rust
use cloud_sdk::transport::{
    BlockingStreamSink, BlockingTransferExecutor, DownloadFailure, EndpointIdentity,
    HeaderValue, PreparedTransfer, StreamCompletion, StreamOutcome, StreamPolicy,
    TransferAuthorization, TransferError, TransportRequest,
};

fn bind<'a>(
    expected: EndpointIdentity<'a>,
    signed: TransportRequest<'a>,
    authorization: HeaderValue<'a>,
    policy: StreamPolicy,
) -> Result<PreparedTransfer<'a>, TransferError> {
    let field = TransferAuthorization::Authorization(authorization);
    PreparedTransfer::new(expected, signed, field, policy)
}

fn download<T: BlockingTransferExecutor, D: BlockingStreamSink>(
    client: &T,
    transfer: PreparedTransfer<'_>,
    sink: &mut D,
    scratch: &mut [u8],
    outcome: &mut StreamOutcome,
) -> Result<StreamCompletion, DownloadFailure<T::Error, D::Error>> {
    client.download_prepared(transfer, sink, scratch, outcome)
}
```

### Completion and failure

- **Upload:** use `FiniteUpload`, nonzero `Declared(n)`, `Direct`, a method
  other than GET/HEAD, and Content-Type. Call
  `upload_prepared(transfer, response_policy, source, scratch, writer)`.
  The provider must ensure the bytes match the signature. The adapter
  validates framing and withholds the last chunk until source EOF. Earlier
  bytes may already have reached the server. The adapter checks for a pending
  response before releasing the last chunk. It rejects a final response
  observed before source completion or before Hyper takes the last chunk.
  That handoff does not prove delivery: a concurrent reply may only become
  visible afterward. A committed bounded response can still be an HTTP
  error; apply the provider's status policy. Inspect delivery phase and any
  observed status before reconciliation. Never infer replay permission.
- **Download:** use a full GET, `FiniteDownload`, `Transactional` and either
  `Declared(n)` or `ExecutorOwned`. Only HTTP 200 without Content-Range and
  with identity coding and explicit length or chunked framing is accepted.
  Size limits apply to actual bytes. The upstream data-frame limit is the
  transfer's `max_observations()`; the driver separately counts source reads,
  sink writes and waits against the observation budget. A sink must hide
  tentative writes, implement synchronous abort and publish atomically on
  successful commit.
  Do any provider-specific digest verification in the sink **before**
  publishing. A failed or cancelled attempt aborts once, including a future
  dropped before polling. The outcome stays `NotStarted` until the stream
  driver starts. After a successful head, failures retain status 200.
  For separate challenge discovery use bounded raw execution with an
  explicit response-header policy; a rejected stream does not expose a body.
- **Limits:** no range assembly, chunk signing, transformation or event
  streams. The request deadline also bounds asynchronous sink writes and
  commit. Callbacks must cooperate: neither blocking code nor an individual
  future poll can be preempted. Do not use the blocking client inside Tokio.
- **Storage:** scratch is cleared on entry and exit. Adapter-owned header
  and upload copies use sanitized storage; header values are marked sensitive.
  The provider owns the source, credential backing storage, sink contents
  and any additional copies it makes. The adapter cannot erase copies in
  third-party HTTP/TLS buffers or the operating system.

## Authorized event POSTs

For a single event-stream request, reserve `client.events()` and use the
authorized raw traits with the expected HTTPS endpoint identity and complete
protected Authorization value. Send a nonempty POST body, `Content-Type`
and `Accept: text/event-stream`. No other request fields are admitted. Require
`MediaType::EVENT_STREAM` in the raw success policy, retain `content-type`,
and bound both the live stream and buffered error body.

Only HTTP 200 with identity framing, a nonzero declared length or chunked
transfer, and the required media type can publish a live source. Check the
retained status and headers first: the committed success body is empty,
**not** evidence that the event sequence completed. Call
`AuthorizedEventExchange::into_source` to take the non-replayable source,
then use the blocking, async or local stream traits. Dropping it abandons
further reads. The original total deadline includes consumer backpressure.
The live data-frame limit is the larger of the success body byte limit and
`MAX_RESPONSE_CHUNKS`. Frames need not correspond to individual events.
The adapter never reconnects or interprets event fields or terminal markers.
