# Generative audio and batch operations

Use the [same caller-owned setup](SCALEWAY_GENERATIVE.md) and project mode
throughout. All six operations take the same C7 bearer snapshot and C12 gate.
Transcription and batch creation require `Approval::BillableMutation`.
Cancellation can leave billed work, so it requires `BillableDestructive`,
not merely `Destructive`. Supply a reviewed cost ceiling for all three.
All operations execute once in blocking, Send or local mode.

| Request | Method and suffix | Result | Approval |
| --- | --- | --- | --- |
| `Audio` | POST /v1/audio/transcriptions | `Audio` | BillableMutation |
| `CreateBatch` | POST /v1/batches | `Batch` | BillableMutation |
| `ListBatch` | GET /v1/batches | `Batches` | Read |
| `GetBatch` | GET /v1/batches/{batch_id} | `Batch` | Read |
| `CancelBatch` | POST /v1/batches/{batch_id}/cancel | `Batch` | BillableDestructive |
| `DeleteBatch` | DELETE /v1/batches/{batch_id} | `Batch` | Destructive |

## Audio

`Audio` encodes the reviewed model, file and optional fields in a
[C11 multipart body](SCALEWAY_WIRE.md). Choose a transcription-capable model
and a public, uncomplicated basename per the
[audio guide](https://www.scaleway.com/en/docs/generative-apis/model-capabilities/query-audio-models/).
Accepted extensions are `wav`, `mp3`, `mpga`, `flac`, `oga` and `ogg`. Bound
file bytes separately from the entire encoded body. The SDK's buffered
request ceiling is 8 MiB including multipart overhead and may be lower than
service limits. Recheck the executor and fingerprint scratch limits too.
File contents are not probed, converted, uploaded elsewhere or logged.

```rust
use cloud_sdk_scaleway::{
    endpoint::GenerativePath, identity::ProjectId,
    generative::{Audio, AudioFormat, Error, Limits, Request, Workspace},
};
# fn audio(project: ProjectId<'_>, mode: GenerativePath, limits: Limits, boundary: &str,
#     filename: &str, file: &[u8], max_file_bytes: usize, model: &str, body: &mut [u8])
#     -> Result<(), Error> {
let mut work = Workspace::default();
let input = Audio {
    boundary, filename, file, max_file_bytes, model, language: Some("fr"),
    prompt: None, response_format: Some(AudioFormat::Json),
    stream: Some(false), temperature: Some(0.0),
};
let prepared = Request::Audio(&input).prepare(project, mode, limits, &mut work, body)?;
# assert!(prepared.read().is_err());
# Ok(())
# }
```

The [pinned schema](https://www.scaleway.com/en/developers/api/generative-apis/v1/schema.yml)
calls `text` a transcript but declares an integer. Match `TranscriptText::Text`
or `TranscriptText::Integer` explicitly. Never silently treat a number as a
transcript. Duration and token usage are observations, not invoices.

## Existing JSONL files

```rust
use cloud_sdk::transport::RequestTarget;
use cloud_sdk_scaleway::{
    endpoint::GenerativePath, identity::{ProjectId, Region, BucketName},
    generative::{Error, BatchEndpoint, CompletionWindow, CreateBatch, Expiration,
        ExpirationAnchor, Limits, Request, StorageFile, Workspace},
};
# fn batch(project: ProjectId<'_>, region: Region, bucket: BucketName<'_>, mode: GenerativePath,
#     expected_target: RequestTarget<'_>, reviewed_https_url: &str, limits: Limits, body: &mut [u8])
#     -> Result<(), Error> {
let mut work = Workspace::default();
let mut host = [0; 253];
let input = StorageFile::new(
    project, region, bucket, expected_target, reviewed_https_url, &mut host,
)?;
let create = CreateBatch {
    input_file_id: input, endpoint: BatchEndpoint::Chat,
    completion_window: CompletionWindow::Day,
    output_expires_after: Some(Expiration {
        anchor: ExpirationAnchor::CreatedAt, seconds: 86_400,
    }),
};
let prepared = Request::CreateBatch(&create).prepare(
    project, mode, limits, &mut work, body,
)?;
# assert!(prepared.read().is_err());
# Ok(())
# }
```

The existing input must be a reviewed virtual-hosted Scaleway Object Storage
URL with an exact query-free `.jsonl` target. Verify row content, access
policy, project, bucket ownership and budget independently. Creation
requires `RemoteState::Satisfied` after those checks. Sending the
reference authorizes remote processing. There is no implicit file creation,
transfer, download, deletion or polling. Expiration values are encoded as
decimal strings in the documented range 3600 through 31536000.

Keep a trusted input identity. Compare `input.verify(&batch.input_file_id)?`
after a separate lookup. For returned output and error files use
`input.verify_result(expected, remote)?` with another independently constructed
`StorageFile`. The result is a C6 bound target for a **separate** signed
[finite transfer](SCALEWAY_TRANSFERS.md). Never forward the inference bearer.
Do not infer filenames from prose: the API description and
[batch guide](https://www.scaleway.com/en/docs/generative-apis/model-capabilities/use-batch-processing/)
use different separators. Inspect returned metadata only in trusted callbacks.

A nonempty output may coexist with errors. Check `BatchStatus`, counts,
individual errors, usage and file integrity. Unknown statuses and missing
counts cannot satisfy `all_rows_completed()`. Cancellation may leave billed
partial results. Re-read state and independently confirm the exact UUID
before either destructive operation (`RemoteState::Satisfied`); neither
deletes storage objects. Reconcile an uncertain submission before considering
a separate plan. Dropping a future does not stop work at the service.

## Pagination

Construct a C12 `CursorPager` with `batch_scope(project, mode)?`,
`CursorKind::After`, `TotalSource::Absent`, size 1 through 100 and room for
36-byte IDs. For each reservation:

1. Construct `ListBatch::from_cursor(&cursor, &mut id_scratch)?`. Cap the
   per-call response budget at the pager's remaining byte allowance.
2. Execute `Request::ListBatch(options)` as a read. Inspect `page.list()`.
3. Call `page.accept(cursor, page_limits, digest)?` before requesting another
   page. Supply a reviewed collision-resistant digest over exactly the
   specified cursor bytes. Clear the caller's ID scratch after use.

A standalone `ListBatch` can instead specify the schema's `limit=0`. Only a
validated `last_id` with `has_more=true` can advance the pager. Mismatched
first/last IDs, duplicates, unsolicited links or totals and cross-scope
acceptance are rejected. No continuation is followed automatically.
