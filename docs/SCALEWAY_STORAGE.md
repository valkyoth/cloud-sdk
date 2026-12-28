# Scaleway Object Storage

Enable `cloud-sdk-scaleway/s3`. The provider is `no_std` with allocation;
the caller supplies the UTC clock, IAM-scoped credentials, origin-bound
transport, response buffers, approval, and retry/reconciliation decisions.
[Executable examples](../crates/cloud-sdk-scaleway/tests/storage.rs) run offline.

## C23: Boundary

- `Storage::new` requires an explicit Project UUID, region and address.
  Use `S3Address::Regional` only for service-root listing. Path style works
  for dotted names; virtual hosting adds exactly one bucket DNS label.
  Origins are HTTPS on port 443 in fr-par, nl-ams, pl-waw or it-mil. No custom
  authority, naked host string, response URL, redirect or implicit region switch.
- Admit a credential using the scope of an **independently configured** trusted
  storage binding. Keep the signer separate from untrusted requests. The check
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
  `python3 scripts/scaleway_s3_inventory.py` against the pinned C2 inventory.

### Execution contract

Inspect the typed request, then call `approve` with the independently expected
action, effect and `Budget` (nonzero caller cost observation, spending ceiling,
UTC validity). This is approval of possible cost including data transfer;
it is not a quote, billing enforcement, or a claim that every request costs
money. A consuming approval binds immutable bytes. The SDK fingerprints the
neutral prepared plan using SHA-256, spends one `CostPermit` attempt, and
disables automatic retries. Use `execute_blocking`, `execute_async` (Send)
or `execute_local_async` with an authorized raw executor. Only CORS preflight
takes anonymous access. Never log the body, target, headers or returned data.

Supply at least `request.response_capacity()` bytes for body scratch and
`cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES` for header scratch.
Both are cleared before dispatch and on completion or cancellation. The raw
media allowlist is checked again after transport commit; nonempty bodies
require a matched media type. XML documents use exact schemas, no DTD and
the standard S3 namespace or no namespace, with explicit exceptions below.
No unsolicited headers, success inferred from an arbitrary 2xx, or follow-up
to an error's Endpoint. Errors carry classifications, never provider messages.

Treat transport failure, cancellation, invalid post-dispatch data and embedded
errors as needing reconciliation before reissuing a mutation. A response
buffering or decoding failure cannot undo an operation on the server.

## C24: Buckets

Add the existing no-default-features `md-5` dependency with zeroize to the
feature. Content-MD5 is Base64 of the digest of the final XML bytes, not hex
or a substitute for SigV4. The C11 codec generates escaped request documents.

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

## C25: Objects

Include the C11 `multipart` feature. See the [object operations](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/api-clients/object-operations.mdx)
and [conditional writes](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/objects/conditional-writes.mdx).

- `list_objects` selects V1, V2 or versions through `Page`. Truncated
  pages must advance. Treat keys as data and validate them with `ObjectKey`
  before dispatch. Unsupported URL-encoding dialects and unknown fields
  fail closed. No auto-pagination or key re-interpretation.
- GET and HEAD take an `Object` and `Read`. Select explicit media types
  (default application/octet-stream), permitted metadata names, strong ETag
  or IMF-fixdate condition and optional exact inclusive range. Check
  Content-Length, range, total, version, ETag, checksum and 200 vs 206.
  An unsatisfied condition is never treated as fresh data. No decompression.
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
Use `Approved::upload_*` for larger PUT or upload-part slices. C9 signs
borrowed immutable bytes and emits incremental aws-chunked frames. Plan
scratch binds the decoded SHA-256, frame size, variant and encoded length
instead of another copy of the object. `AuthorizedUpload` owns the exact
Content-Length framing; the adapter must not double-frame or buffer it.
EOF and final response are both required. In signed SHA-256 trailer mode
the adapter omits the duplicate digest header. This is not a live reader API;
for bounded source memory, read and retire one multipart part at a time.
The adapter and deployment must support the requested wire variant.

## C26: Multipart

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
   for explicit cleanup. ListParts is not in the supported C2 matrix.
