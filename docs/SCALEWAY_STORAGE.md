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
