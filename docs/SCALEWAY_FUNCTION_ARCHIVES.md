# Scaleway function archives

Enable `cloud-sdk-scaleway/control`. The bridge is in `control::archives` and
works with the existing neutral stream traits. The optional `blocking-rustls`
and `async-rustls` features add raw HTTPS clients. You do not need an S3 key,
`s3` or `sigv4`. Nothing packages, unpacks or inspects a ZIP.

Keep three decisions separate:

1. Ask the [Functions v1beta1 control API](https://www.scaleway.com/en/developers/api/serverless-functions/v1beta1/schema.yml)
   for a protected URL response. This is a sensitive read, not code transfer.
2. Check the returned URL and fields against an **independently reviewed**
   target and approve a single Object Storage PUT or GET. Transfer costs
   and code replacement or disclosure are separate from step 1.
3. For an upload, reconcile the staged code and current function, then
   separately approve any deployment. A successful PUT does not deploy.

## Obtain the URL

Select the project, region, function UUID and approved bucket in trusted
configuration. Region is `fr-par`, `nl-ams` or `pl-waw`. Use the same
`S3Address::Path(bucket)` or `S3Address::VirtualHosted(bucket)` in the
control request and the independent storage destination. Neither a custom
origin nor `S3Address::Regional` is transfer authority.

```rust
use cloud_sdk::{authentication::BlockingAuthenticatedTransport,
    transport::{BoundTransport, DeliveryClassified}};
use cloud_sdk_scaleway::{
    control::{CallError, ControlClient, ControlResponse, Intent, execute::WallClockTimestamp,
        functions::v1beta1::api::GetFunctionUploadURL, serverless::{Change, Track}},
    endpoint::S3Address, identity::{ProjectId, Region, ResourceId},
};

fn request_upload<T: BoundTransport + BlockingAuthenticatedTransport>(
    client: &ControlClient<'_, T>, project: ProjectId<'_>, region: Region,
    function: ResourceId<'_>, bucket: S3Address<'_>, size: u64,
    now: WallClockTimestamp, body: &mut [u8], headers: &mut [u8],
) -> Result<ControlResponse<GetFunctionUploadURL>, CallError<T::Error>>
where T::Error: DeliveryClassified {
    let request = GetFunctionUploadURL::request(function.as_str(), size)
        .map_err(CallError::Contract)?;
    let change = Change::Upload(function, size, bucket);
    let intent = Intent::default().sensitive()
        .serverless(project, region, Track::FunctionsBeta1, &change);
    client.read_blocking(&request, intent, now, body, headers)
}
```

For a download the control request has **no** length parameter. The bridge
still requires the exact compressed byte count from an independent source,
such as a trusted artifact manifest.

```rust
use cloud_sdk_scaleway::{
    control::{ContractError, Intent, functions::v1beta1::api::GetFunctionDownloadURL,
        serverless::{Change, Track}},
    endpoint::S3Address, identity::{ProjectId, Region, ResourceId},
};

fn select_download(project: ProjectId<'_>, region: Region, function: ResourceId<'_>,
    bucket: S3Address<'_>) -> Result<(), ContractError> {
    let request = GetFunctionDownloadURL::request(function.as_str())?;
    let change = Change::Download(function, bucket);
    let intent = Intent::default().sensitive()
        .serverless(project, region, Track::FunctionsBeta1, &change);
    // Pass this pair to the same control client's read method.
    let _selection = (request, intent);
    Ok(())
}
```

The checked response privately retains the function and project UUIDs,
region and any requested length. The service does not echo those IDs in the
URL model. The response is not a storage credential for other operations.

## Bind the target

The [Scaleway ZIP upload guide](https://www.scaleway.com/en/docs/serverless-functions/how-to/package-function-dependencies-in-zip/)
shows a presigned S3 URL with the length, content type and host signed.
Use a trusted reviewer to approve the exact **origin-form path and query**
including the order, case, escapes and signature. Match it against independent
resource and artifact policy. Do not copy the candidate URL into the
expectation unchecked. A filename alone does not establish ownership.
A reviewer may examine the decoded `UploadURL::URL` or `DownloadURL::URL`
through `Observed::inspect` in a protected process. Never log the input,
the target or the full link. Do not manually decode URL escapes or rebuild
a query from a map.

```rust
use cloud_sdk::transport::{RequestTarget, StreamLimits};
use cloud_sdk_sanitization::SecretBoxBytes;
use cloud_sdk_scaleway::{
    control::{archives::{ArchiveError, ArchiveReview}, execute::PermitValidity},
    endpoint::{Destination, S3Address}, identity::{ProjectId, Region, ResourceId},
};

fn bind<'a>(project: ProjectId<'a>, region: Region, bucket: S3Address<'a>,
    host: &'a mut [u8], function: ResourceId<'a>, approved_target: &SecretBoxBytes,
    size: u64, validity: PermitValidity) -> Result<ArchiveReview<'a>, ArchiveError> {
    let storage = Destination::s3(project, region, bucket, host)
        .map_err(|_| ArchiveError::Binding)?;
    let limits = StreamLimits::new(size, 65_536, 100_000, 500_000, 8)
        .map_err(|_| ArchiveError::Limit)?;
    approved_target.with_secret(|bytes| {
        let path = core::str::from_utf8(bytes).map_err(|_| ArchiveError::Query)?;
        let target = RequestTarget::new(path).map_err(|_| ArchiveError::Query)?;
        ArchiveReview::new(storage, function, target, size, validity, limits)
    })
}
```

Use `cloud_sdk::transport::MAX_ENDPOINT_HOST_BYTES` for virtual host
storage. The bridge owns a cleared-on-drop copy of the exact reviewed
target. Drop the caller's protected copy promptly too.

- Require one canonical SigV4 S3 query: `X-Amz-Algorithm`,
  `X-Amz-Credential`, `X-Amz-Date`, `X-Amz-Expires`,
  `X-Amz-SignedHeaders` and `X-Amz-Signature`. Reject duplicates, case
  aliases, additional parameters, session tokens and mismatched date,
  region, service or terminator. The issuer and S3 verify the MAC; local
  grammar checks cannot establish cryptographic authenticity.
- Choose a narrow `PermitValidity` interval entirely inside the signed
  interval (TTL 1 to 604800 seconds). A caller-supplied trusted Unix
  `PermitClock` is sampled immediately before dispatch, on first poll for
  async. Expiry is exclusive. Bound the total transfer time separately.
- Support canonical object paths with unreserved ASCII segments only, up
  to 2048 bytes for the complete target. The documented
  `function-<uuid>.zip` key must agree with the function when present.
  Explicitly review opaque keys. No redirects, partial GETs or alternate
  origins. Unsupported links may remain observations but cannot be sent.
- Admit 1 to 104857600 compressed bytes. Set limits and scratch large
  enough for the declared length with room for short writes, EOF,
  observations and backpressure. These are local safety limits.

## Upload staged code

The following function consumes the typed response, the review and a
single source borrow. The digest covers all compressed bytes, not a file
inside the archive. Use the actual digest of the independently approved
artifact. A mismatched final chunk is withheld; already sent bytes cannot
be recalled.

```rust
use cloud_sdk::{operation::PermitClock, transport::BlockingStreamSource};
use cloud_sdk_scaleway::control::{
    ControlResponse, RequestTimeouts, archives::{ArchiveCost, ArchiveReview},
    functions::v1beta1::api::GetFunctionUploadURL,
};

fn upload(
    response: ControlResponse<GetFunctionUploadURL>, review: ArchiveReview<'_>,
    source: &mut impl BlockingStreamSource, sha256: [u8; 32], cost: ArchiveCost,
    clock: &impl PermitClock, timeouts: RequestTimeouts, scratch: &mut [u8],
) -> Result<(), Box<dyn core::error::Error>> {
    let storage = review.blocking_adapter(timeouts)?;
    let transfer = response.approve_archive_upload(review, source, sha256, cost)?;
    transfer.execute_blocking(&storage, clock, scratch)?;
    Ok(())
}
```

The PUT sends `Content-Type: application/octet-stream`. The transport
generates `Host` and `Content-Length` from the reviewed endpoint and declared
framing. Require the exact signed list `content-length;content-type;host`.
Any supplied upload headers must be single, non-null, matching length or
type values. No additional checksum fields or other headers are forwarded.
Only a complete source, EOF and an empty HTTP 200 response count as success.

## Download to staging

The GET profile signs only `host` and accepts no additional request
headers. A trusted transactional sink hides partial output, commits once
on verified completion and rolls back synchronously on abort. Use a
trusted manifest digest when available. With `None` the sink must quarantine
the bytes for independent integrity verification; matching length is not
proof of content.

```rust
use cloud_sdk::{operation::PermitClock, transport::{AsyncStreamSink, StreamOutcome}};
use cloud_sdk_scaleway::control::{
    ControlResponse, RequestTimeouts, archives::{ArchiveCost, ArchiveReview},
    functions::v1beta1::api::GetFunctionDownloadURL,
};

async fn download(
    response: ControlResponse<GetFunctionDownloadURL>, review: ArchiveReview<'_>,
    sink: &mut (impl AsyncStreamSink + Send), sha256: [u8; 32], cost: ArchiveCost,
    clock: &(impl PermitClock + Sync), timeouts: RequestTimeouts, scratch: &mut [u8],
    outcome: &mut StreamOutcome,
) -> Result<(), Box<dyn core::error::Error>> {
    let storage = review.async_adapter(timeouts)?;
    let transfer = response.approve_archive_download(review, Some(sha256), cost)?;
    transfer.execute_async(&storage, clock, sink, scratch, outcome).await?;
    Ok(())
}
```

Both transfer handles support all three modes. With `control` alone pass a
separate trusted executor bound to the reviewed official S3 endpoint.
Do not pass a control client. The only authorization is the protected
target (`TransferAuthorization::PresignedQuery`). Executors must enforce
HTTPS, exact endpoint identity, identity coding, finite framing and
one attempt without credentials, redirects or retries of their own.

| Method | Executor | Source or transactional sink |
| --- | --- | --- |
| `execute_blocking` | `BlockingTransferExecutor` | `BlockingStreamSource` or `BlockingStreamSink` |
| `execute_async` | `AsyncTransferExecutor` | `AsyncStreamSource + Send` or `AsyncStreamSink + Send` |
| `execute_local_async` | `LocalTransferExecutor` | `LocalAsyncStreamSource` or `LocalAsyncStreamSink` |

```rust
use cloud_sdk::{
    operation::PermitClock,
    transport::{LocalAsyncStreamSource, LocalTransferExecutor},
};
use cloud_sdk_scaleway::control::archives::{ArchiveFailure, ArchiveUpload};

async fn local_put<S: LocalAsyncStreamSource>(
    approved: ArchiveUpload<'_, '_, S>, storage: &impl LocalTransferExecutor,
    clock: &impl PermitClock, scratch: &mut [u8],
) -> Result<(), ArchiveFailure> {
    approved.execute_local_async(storage, clock, scratch).await
}
```

## Reconcile before deploying

Use `ArchiveCost::Billable(PlanCost)` with a separately observed price and
spending ceiling, including egress. Choose `VerifiedFree` only when you have
established the transfer incurs no charge. Neither decision is a quote,
IAM permission or a service-side billing limit.

Approval consumes the checked response. Execution consumes approval even
when preflight fails or an unpolled future is dropped. Internal protected
storage and stream scratch are cleared on drop. Clear caller-owned data
separately. An issuer may still accept another copy of a signed URL until
expiry; the SDK cannot revoke that bearer credential.

On `ArchiveFailure` inspect `phase()`, `observed_status()` and `error()`,
never the URL. `NotSent` means this attempt did not dispatch. After uncertain
delivery, cancellation during a PUT or an unexpected response, reconcile
with the service before making a fresh decision. Treat any partial write
as potentially visible. A GET sink must not publish failed output.

After a successful PUT, independently verify the staging outcome, identity,
version and artifact. Coordinate writers: an unrelated update can redeploy
or replace staged code. Re-read the exact function and namespace in the
original project and region. Only then construct a **new** billable
destructive deployment decision. This example stops at review.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{
        ControlClient, Intent, functions::v1beta1::api::DeployFunction,
        execute::{Approval, Decision, PermitContext, PermitValidity, PlanCost, PlanStorage, RemoteState},
        serverless::{Change, Track, Workload},
    },
    identity::{ProjectId, Region},
};

fn review_deployment(
    client: &ControlClient<'_, impl BoundTransport>, project: ProjectId<'_>, region: Region,
    fresh: Workload<'_>, cost: PlanCost, remote: RemoteState, context: PermitContext<'_>,
    validity: PermitValidity,
) -> Result<(), Box<dyn core::error::Error>> {
    let request = DeployFunction::request(fresh.id.as_str())?;
    let change = Change::DeployFunction(fresh);
    let intent = Intent::default().sensitive()
        .serverless(project, region, Track::FunctionsBeta1, &change);
    let prepared = client.prepare(&request, intent)?;
    let mut storage = PlanStorage::new();
    let _plan = prepared.review(Decision::Confirm {
        approval: Approval::BillableDestructive(cost), remote, context, validity,
    }, &mut storage)?;
    Ok(())
}
```

See [serverless lifecycle](SCALEWAY_SERVERLESS.md) for deployment state and
[control execution](SCALEWAY_CONTROL.md) for the separate one-shot dispatch.
Neither the transfer nor the deployment review invokes application code.
