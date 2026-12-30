# Generative event streams

Enable `generative` and use the same [project and C7 bearer setup](SCALEWAY_GENERATIVE.md).
The feature adds no native executor by default. Supply an authorized event
exchange or enable an existing native adapter separately. No anonymous
fallback, reconnection, redirect, retry, persisted event ID or parallel
background request is used.

| Request | POST suffix | Event data |
| --- | --- | --- |
| `ChatStream(&chat)` | /v1/chat/completions | `EventData::Chat` |
| `ResponseStream(&response)` | /v1/responses | `EventData::Response` |
| `AudioStream(&audio)` | /v1/audio/transcriptions | `EventData::Audio` |

Both project path modes work as in the corresponding finite operations.
The typed request sets `stream=true`, selects `Accept: text/event-stream`
and uses a separate operation ID. Contradictory inputs and execution methods
fail before dispatch. Include the
[audio multipart overhead](SCALEWAY_GENERATIVE_BATCH.md) in the request
budget. The three protocols follow the
[pinned Scaleway schema](https://www.scaleway.com/en/developers/api/generative-apis/v1/schema.yml),
including its mandatory `data: [DONE]`, not an arbitrary compatible upstream
API. The SDK never invokes a tool, follows an event URL or interprets a retry
hint as authority.

## Pulling events

This example uses `async-rustls`, caller-owned storage and the same reviewed
inputs as [priced JSON requests](SCALEWAY_GENERATIVE.md). The callback must
approve the exact request and provide a billable decision for that project.
Keep output provisional until the protocol is complete. Set the streaming
byte limit no higher than `limits.response`. No response-sized body
allocation is needed.

```rust
use cloud_sdk_scaleway::{
    credentials::{BearerToken, CredentialSnapshot},
    endpoint::GenerativePath,
    generative::{async_adapter, Buffers, Chat, Clock, Event, Field, Limits, Request,
        RequestTimeouts, StreamBuffers, StreamOptions, StreamProgress, Workspace},
    identity::ProjectId,
    progress::RateGate,
    wire::sse,
    workflow::Confirmation,
};
use cloud_sdk::{retry::FingerprintHasher, transport::TransportRequest};

# type Reason = Box<dyn core::error::Error>;
# async fn stream<'a>(
#     project: ProjectId<'_>, mut chat: Chat<'_>, timeouts: RequestTimeouts,
#     snapshot: &CredentialSnapshot<'_, BearerToken>, clock: &(impl Clock + Sync),
#     gate: &mut RateGate<'_>, inspect_exact_request: impl FnOnce(TransportRequest<'_>)
#         -> Result<Confirmation<'a>, Reason>, mut consume_provisional: impl FnMut(Event) -> Result<(), Reason>,
#     hasher: &impl FingerprintHasher, canonical_scratch: &mut [u8], digest_storage: &mut [u8],
# ) -> Result<StreamProgress, Reason> {
let mode = GenerativePath::Project;
let client = async_adapter(project, mode, timeouts)?;
let limits = Limits { request: 8192, response: 65536, output_tokens: 512 };
let mut work = Workspace::default();
let mut body = [0; 8192];
chat.options.stream_options = Field::Value(StreamOptions { include_usage: Some(true) });
let framing = sse::Limits {
    max_line_bytes: 4096,
    max_event_bytes: 16384,
    max_events: 2048,
    max_stream_bytes: 65536,
};
let mut decoder = vec![0; framing.scratch_bytes()?];
let mut chunk = [0; 2048];
let mut error_body = [0; 4096];
let mut headers = [0; 2048];
let buffers = StreamBuffers::new(
    Buffers::new(&mut error_body, &mut headers), framing, &mut decoder, &mut chunk,
)?;
let prepared = Request::ChatStream(&chat).prepare(
    project, mode, limits, &mut work, &mut body,
)?;
let billable_decision = prepared.review(inspect_exact_request)??;
let mut plan = prepared.confirm(billable_decision, canonical_scratch, digest_storage, hasher)?;
let mut permit = plan.authorize(clock.now())?;
let call = permit.begin(clock.now())?;
let mut events = call.open_async(
    client.events(), snapshot, clock, gate, buffers,
).await?;
while let Some(event) = events.next_async().await? {
    consume_provisional(event)?;
}
let progress = events.progress();
# Ok(progress)
# }
```

Use `open_blocking` and `next_blocking` without `await` for a raw blocking
client. Use `open_local` and `next_local` for a local executor. Each open
consumes one C13 `Approval::BillableMutation` attempt and one exchange, and
checks the head and observes C12 quota before returning any source. A quota
observation error stops the gate for future calls but does not discard an
admitted stream. Opening does **not** read event data. The error handshake needs
`min(4096, limits.response)` body bytes. Successful HTTP 200 carries no
buffered body; `Delivery::Checked` is only delivery of the response head.

Custom transports implement `AuthorizedEventExchange` and the matching
authorized raw traits with a non-replayable stream source. Match the exact
HTTPS authority before copying a credential or starting I/O. Bound the raw
source at the reviewed response bytes and enforce timeouts through EOF.
The [native adapter](../crates/cloud-sdk-reqwest/TRANSFERS.md) requires
identity encoding and nonzero declared length or chunked framing, and
retains a single deadline including backpressure.

## Completion and cancellation

- A pull returns at most one protected event. No further source reads occur
  until another pull. C11 bounds line bytes, event bytes including comments,
  number of events (including the marker), and total wire bytes. A stream
  can tolerate at most 16 consecutive `Wait` observations. Async paths
  cooperate after 64 source reads. A pending producer still requires a
  caller or transport deadline.
- Only a fully framed terminal marker followed by clean EOF returns
  `Ok(None)`. Empty streams, trailing events, truncated fields, changed
  response identity, missing choice finishes, missing requested usage and
  remote errors fail closed. Keep intermediate output provisional. Even
  after normal EOF, `progress.full_output()` is false for chat length limits.
  It never asserts semantic correctness or successful tool execution.
- Chat accepts message records and indexed deltas. A requested usage-only
  chunk is checked once, not added repeatedly. Responses use the documented
  `id`, `model` and `output` records, not arbitrary event envelopes. Once
  the response is marked in progress, an item finishing on its own does
  not finish the response. Each `in_progress` item needs a `completed`
  item with the same nonempty ID. Neither usage nor response completion
  closes an item. Up to 128 distinct IDs can be open at once. An in-progress
  item without a usable ID cannot be matched and prevents completion.
  Review and validate assembled tool arguments independently before any action.
- Transcription accepts `transcript.text.delta` and `transcript.text.done`
  with protected text and optional token probabilities. The SDK does not
  require `transcript.text.done`: deltas followed by `[DONE]` and clean EOF
  can yield `full_output() == true` without a final transcript. If you need
  final text, require an `EventData::Audio` event with kind
  `transcript.text.done` and a populated `text` field as well as clean completion.
- After `Err`, inspect `events.progress()` for admitted events, bytes read
  (including a chunk that exceeded the stream limit) and optional usage.
  Missing usage is unknown, not zero. Dropping a polled read
  closes the source and clears the decoder and chunk; subsequent reads fail
  with `Error::Closed`. `events.cancel()` returns the final progress and also
  clears storage. Dropping the whole sequence likewise abandons the stream.
  Neither reverses billing, stops remote work nor permits another attempt.
  An abandoned open can be `PossiblySent` even if the body was never read.
- Model-generated text, IDs, transcripts, fragments and probabilities must
  not be logged. Text copied out of inspection callbacks is caller-owned.
  The SDK clears its guarded buffers, not lower-level network or OS storage.
