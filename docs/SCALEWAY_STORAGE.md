# Scaleway Object Storage

Enable `cloud-sdk-scaleway/s3`. The provider is `no_std` with allocation;
the caller supplies the UTC clock, IAM-scoped credentials, origin-bound
transport, response buffers, approval, and retry/reconciliation decisions.
[Executable examples](../crates/cloud-sdk-scaleway/tests/storage.rs) run offline.

## Boundary

- `Storage::new` requires an explicit Project UUID, region and address.
  Use `S3Address::Regional` only for service-root listing. Path style works
  for dotted names; virtual hosting adds exactly one bucket DNS label.
  Origins are HTTPS on port 443 in fr-par, nl-ams, pl-waw or it-mil. No custom
  authority, naked host string, response URL, redirect or implicit region switch.
- Admit a credential using the scope of an **independently configured** trusted
  storage binding. Use `Storage::credential_scope` for `Credentials` with
  an `AccessKeyPair`. Pass a fresh `SigningSnapshot` containing the generation
  and a live `StorageClock`. Its `PermitClock` returns UTC Unix seconds;
  `credential_time` returns the corresponding monotonic timestamp.
  Supply trusted clocks that never move backwards. They are sampled during
  execution, not when constructing a future. Rotation, rejection and cancellation
  after handoff can invalidate the generation. The check
  includes provider, service, origin, project and route audience. It cannot
  prove bucket ownership or IAM rights; the service enforces permissions.
- Supply raw UTF-8 keys (1..1024 bytes). Preserve case, Unicode representation
  and trailing slash. No URL decoding or normalization. The neutral request
  target excludes leading or doubled slashes, dot components, controls,
  percent, backslash, question mark and fragment delimiter in keys. Other
  reserved bytes are upper-case percent-encoded. Incompatible keys fail closed.
- The [S3 support table](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/api-clients/s3-api-support.mdx)
  selects operations, not the larger [botocore model](https://github.com/boto/botocore/blob/90ffd2092716bd2792a7eceb0dedfb59af833496/botocore/data/s3/2006-03-01/service-2.json).
  `Action::ALL` and `Action::lookup` are descriptive, not dispatch APIs.
  Aliases: GetService/ListBuckets, CreateMultipart/CreateMultipartUpload,
  ListMultipart/ListMultipartUploads, PutObjectCopy/CopyObject, OPTIONS object
  and POST object. No ListParts, replication, notification, deprecated
  lifecycle alias, or public-access-block RPC. Run
  `python3 scripts/scaleway_s3_inventory.py` against the pinned inventory.

### Execution contract

Inspect the typed request, then call `approve` with the independently expected
action, effect and `Budget` (nonzero caller cost observation, spending ceiling,
UTC validity). Check `Action::requires_observation`. Destructive, access,
retention, publication and full tag replacement decisions require
`approve_observed` with an independently established `RemoteState::Satisfied`.
A stale, no-change or missing required observation fails before signing.
This is approval of possible cost including data transfer;
it is not a quote, billing enforcement, or a claim that every request costs
money. The workflow's `OperationPolicy` binds the immutable request to the reviewed
method, service, operation and impact. Its scoped `Confirmation` checks the
cost, observation and risk. The raw and finite transports do not use the workflow's
buffered `Attempt::execute_*` interface. At dispatch, the SDK fingerprints
the final neutral plan with the contract hash, exact effect, observation
and transfer profile using SHA-256, spends one `CostPermit` attempt, and
disables automatic retries. Use `execute_blocking`, `execute_async` (Send)
or `execute_local_async` with an authorized raw executor whose errors implement
`DeliveryClassified`. Only CORS preflight takes anonymous access. Never log
the body, target, headers or returned data.

For signed raw requests, a 401 or 403 rejects the credential generation.
Known non-delivery or another final status releases the lease, even if the
transport cannot finish reading the response. Uncertain delivery without a
final status rejects the generation. Releasing a lease does not authorize a retry.

For buffered calls and streaming uploads, `Error::NotSent` means the transport
reported non-delivery without an observed HTTP status. `Error::DeliveryUnknown`
means the SDK cannot confirm the outcome. Reconcile before repeating a
mutation. Neither error triggers an automatic retry.

Supply at least `request.response_capacity()` bytes for body scratch and
`cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES` for header scratch.
Both are cleared before dispatch and on completion or cancellation. The raw
media allowlist is checked again after transport commit; nonempty bodies
require a matched media type. XML documents use exact schemas, no DTD and
the standard S3 namespace or no namespace, with explicit exceptions below.
No unsolicited headers, success inferred from an arbitrary 2xx, or follow-up
to an error's Endpoint. Errors carry classifications, never provider messages.
For an admitted non-success response, unrecognized or malformed error XML
falls back to the HTTP status. Embedded errors in 200 responses still require
valid XML.

Treat transport failure, cancellation, invalid post-dispatch data and embedded
errors as needing reconciliation before reissuing a mutation. A response
buffering or decoding failure cannot undo an operation on the server.

## Buckets

The optional feature reuses the workspace's no-default-features `md-5`
implementation for S3 compatibility only. Content-MD5 is Base64 of the digest of the final XML bytes, not hex
or a substitute for SigV4. The codec generates escaped request documents.

- `list_buckets` (`GetService`) takes optional page inputs and returns a
  typed owner, records and continuation. The SDK caps a page at 1000. Supply
  a fresh assessment and approval per page, and guard against token cycles.
  The empty default produces the documented service request.
- `create_bucket` defaults to a private, empty-body regional request. The
  location constraint, when selected, comes exclusively from that region.
  Creation with Object Lock requires `Irreversible`, as does enabling
  versioning. Suspension uses `Destroy`. Neither suspending nor deleting the
  bucket removes existing versions. Delete never attempts cleanup.
- `with_expected_owner` takes an independently established UUID or UUID
  pair. It compares exact listing/ACL owner IDs and sends the model's
  expected-owner header on admitted requests. Unsupported owner combinations
  fail locally. Do not rely solely on a compatibility server enforcing that
  header. Bind the credential to its actual preferred IAM Project.
- Head and location requests never infer access on 403 or adopt a returned
  region. Versioning also accepts the documented legacy namespace, bound to
  the already selected bucket and region.
- Tag, CORS and lifecycle writes replace entire configurations. Read current
  state first; do not assume compare-and-swap. Limits: 50 bucket tags,
  100 CORS rules (64 KiB), 1000 lifecycle rules, 2 MiB / 24,000 elements
  per XML document. [Lifecycle reference](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/storage-classes/lifecycle-rules-reference.mdx):
  prefix/tag/And filters, One Zone then Glacier transitions, dates or days,
  noncurrent versions and retention counts, marker expiry and abort rules.
  No mixed date/day ordering, unsupported tiers, MFA Delete, ACL-at-create,
  AWS directory-bucket placement or object-size filter extensions.
  IAM, regional availability and actual current class remain server checks.

## Objects

The feature includes the multipart codec. See the [object operations](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/api-clients/object-operations.mdx)
and [conditional writes](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/objects/conditional-writes.mdx).

- `list_objects` selects V1, V2 or versions through `Page`. Truncated pages
  must advance. A key-only marker skips that key. A version or multipart
  upload marker may continue within the key, but must not repeat the same
  position. Treat keys as data and validate them with `ObjectKey`
  before dispatch. Unsupported URL-encoding dialects and unknown fields
  fail closed. No auto-pagination or key re-interpretation.
- GET and HEAD take an `Object` and `Read`. Select explicit media types
  (default application/octet-stream), permitted metadata names, strong ETag
  or IMF-fixdate condition and optional exact inclusive range. Check
  Content-Length, range, total, version, ETag and checksum. Ranged GET requires
  206. Ranged HEAD accepts 200 or 206 with an exact Content-Range and length.
  Whole-object GET and HEAD require 200.
  An HTTP 304 or 412 reports a precondition result, not fresh data or a
  region redirect. For GET, the selected range or known full size must fit
  the response budget. HEAD does not download the object. No decompression.
- PUT and copy default to `CreateOnly`. `Match` requires one strong ETag;
  `Overwrite` requires `Destroy`. Copy requires a version or matching source
  ETag on a same-region, same-project client. A 200 Error is a failure.
  No fallback on a policy's 403 or 501. No inference that an ETag is MD5.
- Versioned tagging is separate from bucket tagging (10-tag limit).
  Restore returns an acknowledgement, not completion. Delete never silently
  bypasses retention. Multi-delete requires 1..1000 distinct key/version
  pairs, exact outcomes and no quiet mode. A successful `BatchResult` can
  still contain failures: check `all_deleted()` and each `Outcome`.
- CORS OPTIONS uses anonymous transport only. POST is a header-authenticated
  bounded multipart form (8 MiB encoded) with one exact key, checksum and
  binary file, not browser POST-policy issuance. It requires destructive
  approval and never follows a redirect. Compatibility of the documented
  header authorization with a specific deployment is not live-tested.
- `with_presigned` supports GET, HEAD, PUT and upload part. Share all required
  headers as well as the URL, never log it. The URL outlives the one local
  issuance attempt and can be replayed remotely until expiry. The SDK
  cannot enforce local response checks on the recipient.

### Transfer contract

Use `Checksum::of` or `Checksum::from_base64` for full SHA-256. A composite
checksum is not a full-object digest. PUT can require SHA-256 echo; SigV4
always binds buffered data. CRC and SHA-1 are not silently substituted for
the selected algorithm. [Scaleway checksum matrix](https://www.scaleway.com/en/docs/object-storage/reference-content/supported-checksums/).

`Downloaded::commit_*` consumes a verified bounded payload and an independent
expected digest. `RangedDownload` uses exact ETag-pinned GETs (up to 16 MiB
per response), fresh approval/time per range, and one transactional sink
commit after final length and SHA-256 verification. Use only a sink with
non-visible provisional writes and synchronous rollback on abort. No
assumption that a non-transactional destination can undo output.

The buffered neutral plan cap is 16 MiB including 32 KiB framing allowance.
Use `Approved::upload_*` for nonempty PUT or upload-part slices. This calls
`DataTransfer::upload_body_*` with a scoped generation and signature.
Zero-byte PUT uses buffered execution. The default content type for these
requests is application/octet-stream. Choose `UploadEncoding::Identity` or
explicit `Chunked` with a signed variant; no other content coding is implied.
Both streaming profiles reject a PUT with `Properties::encoding` (for example
`gzip`) as `Error::Unsupported` before dispatch. Use buffered PUT within its
limit, or set the encoding at multipart initiation and upload the encoded bytes
as parts.
Plan scratch binds the decoded SHA-256, decoded length, frame size and variant
instead of another copy of the object. The transfer binds the exact signed length in
`PreparedTransfer`. Do not double-frame, buffer, follow redirects or replay.
The success response must have an empty body and no Content-Type. Checked
EOF and a final response are both required. Signed SHA-256 trailer mode
requires explicit `Upload.sha256` or `Checksums::CompositeSha256`; it omits
the duplicate request header but requires the checksum echo. This is not a live reader API;
for bounded source memory, read and retire one multipart part at a time.
The adapter and deployment must support the requested wire variant.

## Multipart

The [Scaleway limits](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/objects/multipart-uploads.mdx)
are not AWS's 10,000 parts. `Plan` accepts 1..1000 contiguous parts, a
5,000,000..5,000,000,000 byte part size and a positive object length up to
5,000,000,000,000 bytes. Only the last part may be shorter. These decimal
limits follow the source's MB/GB/TB units. Use a larger than minimum part
size when interoperating with endpoints enforcing a 5 MiB floor.

1. Prepare `create_multipart_upload` with the exact key, plan, metadata and
   storage class. Retain the checked `Session` and upload ID. Incomplete
   uploads can remain billable. A lost initiation reply needs independent
   investigation; matching a key alone cannot recover a trusted session.
2. Use `Session::next_part` and `Plan::range`. Submit exactly one
   `upload_part` or `upload_part_copy` at a time. The copy source must
   be pinned by version or strong validator. Persist the request's
   `multipart_checkpoint` **before sending**. Call `Session::record` on
   checked success, then persist an updated `Session::checkpoint`.
3. Both snapshots use versioned HMAC-SHA256 with a dedicated caller key.
   Authenticate before parsing. They are **not encrypted**. Protect snapshot
   confidentiality, keep the MAC key separate, and maintain an independent,
   monotonic generation, trusted upload ID, destination, key and plan.
   Use `Session::resume` with those expectations, never values extracted
   from the snapshot. Do not fork or concurrently resume the same generation.
4. Conditional writes apply to `complete_multipart_upload`, not initiation
   or individual parts. No completion before every checked receipt. The
   composite SHA-256 profile includes each part digest in the ordered
   manifest. The result must match SHA-256 over the concatenated raw digests
   with the part-count suffix. A signed trailer replaces the header but still
   requires the response echo. Content-MD5 mode does not imply a verified
   full multipart checksum. Run `python3 scripts/scaleway_s3_checksums.py`.
5. Call `Session::confirm` with the returned terminal receipt. A missing
   receipt, embedded error, unexpected location, bad digest or cancellation
   leaves the session pending. `reconcile` uses only ListMultipartUploads.
   Listing absence is inconclusive; inspect object versions independently.
   Only after stopping earlier writers, observing the same active upload
   and explicitly calling `reopen_after_quiescence` can work resume.
   Replacement of an uncertain part requires destructive intent. There is
   no implicit abort. Use `abort_multipart_upload` and confirm its receipt
   for explicit cleanup. ListParts is not in the supported matrix.

## Access and protection

See [bucket operations](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/api-clients/bucket-operations.mdx),
[policy syntax](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/access-control/bucket-policies.mdx),
[Object Lock](https://www.scaleway.com/en/docs/object-storage/how-to/use-object-lock/)
and [SSE-KMS](https://www.scaleway.com/en/docs/object-storage/api-cli/enable-sse-kms/).

- ACL operations accept the documented canned permissions or a typed XML
  replacement. An XML write needs an independent expected owner, that
  owner's FULL_CONTROL grant, and at most 100 distinct grants. Canonical
  IDs must be UUIDs or UUID pairs, not legacy numeric IDs. Only the exact
  AllUsers and AuthenticatedUsers group URIs are recognized, never resolved.
  Group administration and object WRITE grants are not offered. Public or
  authenticated-user-wide access requires `Intent::Publish`.
- Policies are whole replacements in the current 2023-04-17 Allow dialect.
  Specify `user_id` or `application_id` with typed SCW principals. Bare IDs,
  AWS ARNs, Deny, unsupported globs, unknown fields, duplicate JSON members,
  duplicate grants within a statement and ambiguous conditions are rejected.
  Only the bound bucket, all its objects or a directory prefix can be selected.
  The closed 43-token permission list does not expand the executable matrix.
  Both global action grants and everyone principals require Publish even
  with conditions. Inspect the complete change; approval does not compute
  a policy diff or guarantee continuing access for the caller.
- The JSON budget is 20 KiB (40 KiB only for a single escaped Policy
  wrapper), 100 statements, 100 subjects/resources per statement and 32
  condition pairs. IP/CIDR, VPC, referer, UTC/epoch, TLS, listing-prefix
  and conditional-object-creation tests are typed and operator-checked.
  Referer values are never fetched. Server-side IAM remains authoritative.
  `get_bucket_policy_status` reads IsPublic; it cannot set access blocks.
- Website settings are local index and optional error documents only.
  Enabling a website requires Publish and never implicitly changes ACLs.
  No routing rules, redirects, callback URLs or remote resource loading.
- Bucket defaults and object properties support native AES256 and aws:kms.
  KMS requires a project/region-bound key ID from trusted configuration;
  observed IDs are not such bindings. Explicit encryption on PUT, copy
  with replaced properties and multipart initiation requires confirmation
  in response headers. No raw customer keys, SSE-C or fallback to plaintext.
- Enable Object Lock only after confirming versioning. Carry the observation
  with `with_object_lock` to prevent suspension. Lock configuration changes
  require Irreversible, even if removing a bucket default. A missing default
  never means Object Lock can be disabled. Legal hold and retention writes
  target explicit object versions, not the mutable current key. Obtain
  current retention independently before preparing a replacement. No
  compliance downgrade or shortening; a governance reduction requires
  explicit bypass plus BypassGovernance. Dates must cover the permit window.
  Legal-hold removal, policy deletion and encryption-default removal require
  RemoveProtection. These checks do not replace server-side state checks or
  prevent races. No implicit modification on upload or blanket batch bypass.

## Checking coverage

The `s3` feature adds no HTTP implementation or runtime. The provider
integration example and the unit tests use synthetic credentials only.
Test without network access after fetching the locked dependencies:

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --features s3
python3 scripts/scaleway_s3_checksums.py
python3 scripts/check_scaleway_protocol_execution.py
```

The isolated gate counts a mode only after a checked reply. Each action
binds the exact reviewed contract ID and digest, not a row inferred from
an action name. This verifies 57 supported operations across three modes;
it does not imply support for all AWS extensions or certify a live account.
