# Scaleway Signature Version 4

Offline protocol evidence only. Signing does not establish provider support
for a particular operation or authorize a transaction. No FIPS claim is made.

## Boundary and integration

Enable `cloud-sdk-scaleway/sigv4`. The empty default stays unchanged. All
signing code uses `core` and `alloc`. The [signing policy](SIGNING_INPUT_POLICY.md)
assigns algorithm and signed-header selection to providers. The neutral v2
binary snapshot is not the SigV4 wire format. Do not feed one to the other.
See the [dependency review](SCALEWAY_DEPENDENCIES.md) for admission records.

For protected material use `Credentials<AccessKeyPair>` bound to the exact
`Destination::authentication(...).credential_scope()`. Reserve one attempt
against the independently prepared route. Its `sign`, `presign` and
`sign_stream` methods consume the dispatch's single material use. Supply the
same clock observation as both monotonic seconds and UTC Unix seconds. The
remaining lifetime is checked before addition to UTC; rollback, overflow, or
an excessive presign duration is an error. Classify the dispatch even on
failure. A local rotation cannot revoke an already shared URL.

The signed transport must retain the prepared policy, permission evidence
and credential generation, check the actual destination immediately before
opening and use only the resulting head and body. Never rebuild a request
from a detached authorization value, follow redirects, or replay a partially
delivered PUT.

## Inputs and outputs

`signing::SigningCredentials::new(scope, access, secret, expires_at)` borrows
one protected snapshot. Derive `AuthenticationScope` from trusted credential
metadata, **not** from an untrusted request. Access identifiers are 1-256 ASCII
alphanumerics, hyphens or underscores; secrets are 1-256 graphic ASCII bytes.
The optional deadline and every signing/dispatch time are caller-observed
`cloud_sdk::authentication::UnixTime` UTC seconds, not monotonic credential
timestamps. The module example shows scoped access through `SecretBoxBytes`.

All modes require an operation ID and `PreparedRequest` with mandatory,
matching provider (`scaleway`), service and endpoint authentication rules.
Account, tenant and audience requirements are evaluated by the core policy.
Only fixed or matching region-derived HTTPS port 443 origins with base path
`/` are admitted. A received URL never selects a credential destination.

| Service ID | Host | Regions | Header methods |
| --- | --- | --- | --- |
| `s3` | `s3.<region>.scw.cloud` or one DNS bucket label before it | `fr-par`, `nl-ams`, `pl-waw`, `it-mil` | GET, HEAD, PUT, POST, DELETE |
| `sqs` | `sqs.mnq.<region>.scaleway.com` | `fr-par`, `nl-ams` | GET, POST |
| `sns` | `sns.mnq.<region>.scaleway.com` | `fr-par`, `nl-ams` | GET, POST |

The service name and region are derived from that exact origin, not free-form
signature options. No IAM, STS session tokens, SigV4a, custom CNAMEs, websites,
additional regions or messaging presigns. URL and operation construction,
product-level parameter validation and resource permissions remain outside the
signer. A matching scope is not proof of remote key provenance or IAM authority.

- `sign(prepared, &keys, now)`: SHA-256 of exactly the immutable body, including
  empty bodies. S3 includes `x-amz-content-sha256`; messaging signs the body
  digest without that S3 header. GET, HEAD and DELETE require empty bodies.
- `presign(prepared, &keys, now, seconds)`: S3 object GET/HEAD or checksum-bound
  PUT. Query signing uses the standard `UNSIGNED-PAYLOAD` marker. PUT also
  generates and signs a base64 `x-amz-checksum-sha256` for the supplied bytes.
  Require a destination enforcing this checksum. There is no arbitrary-body
  grant. PUT uploads allow no query or one each of `partNumber` and `uploadId`;
  copy-source and bucket-only grants are refused. Never share sensitive signed
  headers by accident. The URL alone does not carry any required extra headers.
- `SignedRequest::open(actual_endpoint, now)` returns a redacted `WireHead`
  and exact body. Emit every header once, including Host (or equivalent
  authority), preserving the target, method, and prepared values. Only
  `with_presigned_url(now, callback)` constructs a full temporary sharing URL.
- `sign_stream(prepared, &keys, now, variant, chunk_size)`: explicit S3 PUT
  compatibility profiles described below. An ordinary header-signed body is
  never silently converted to a stream.

Use UTC between 1970-01-01 and 9999-12-31 inclusive. One instant determines
both the timestamp and scope date. Opening before issuance or at/after the
exclusive deadline fails. Header/stream dispatch has a local 900-second
ceiling shortened by credential expiry. Presigns require 1-604800 seconds and
cannot exceed the credential deadline. Real clock skew, remote revocation and
expiration after bytes escape the SDK cannot be checked offline.

## Canonicalization and limits

The signer uses the validated origin-form target, not a decoded URL. S3 paths
must already use unreserved bytes, slashes, and uppercase percent triplets;
they are neither normalized nor double-encoded. Encode literal plus as
`%2B`, space as `%20`, and non-ASCII text as escaped UTF-8 bytes before
preparing. Messaging uses the standard second encoding pass. The core
`RequestTarget` intentionally cannot represent repeated separators, dot
segments, escaped structural separators or literal escaped percent in paths.
Do not silently rewrite such S3 keys. Supporting them needs a separately
reviewed opaque-key transport extension before claiming full key coverage.

Only absent or canonical queries are accepted. Sort encoded (key, value)
pairs, preserve duplicates and render bare flags with `=` in the canonical
form. Preserve original query order on the wire. Reject form and provider-link
dialects, pre-existing authentication fields and ambiguous caller overrides.
Core request headers reject duplicate names case-insensitively. Include all
prepared headers, lowercase and order their names, and compress interior
whitespace in canonical values only. Add the exact host and the required
signing fields once. The complete header set (including generated fields)
must fit 32 headers, 8192 aggregate bytes, 1024 per value. Final targets fit
8192 bytes and canonical scratch is bounded by 49152 bytes.

### Streams

`StreamingVariant::Signed` chains each chunk and a zero chunk to its
predecessor. `SignedSha256Trailer` also hashes the decoded data incrementally,
signs the canonical SHA-256 trailer after the zero chunk, and emits both
trailing fields. Both sign the exact encoded Content-Length. Choose a decoded
chunk size from 8192 through 16777216 bytes; only the last may be shorter.
Unsigned chunks and caller-supplied payload digests are not accepted.

Call `SignedStream::open(actual_endpoint, now)` once. The returned `SignedBody`
implements the neutral blocking, Send-async and local-async source interfaces.
It reads only the original immutable body slice; encoding is incremental, but
this is not an unbuffered file or socket input adapter. The caller owns output
scratch cleanup and transport cancellation. An empty scratch buffer before
completion aborts the chain. Source EOF means the terminal frame was read,
not that the server accepted the upload. Check the response independently.

### Cleanup

The SDK uses `cloud-sdk-sanitization` for all owned sensitive material:
`SecretBuffer` for temporary key, digest and checksum bytes, `SecretBoxBytes`
for a fixed derived key, and `sanitize_string` for complete capacity on drop.
Text storage reserves fallibly before writing and never reallocates populated
secret data. Intermediate HMAC outputs overwrite the same protected slot.
Ordinary signing drops the key immediately. Streaming drops it after producing
the terminal frame, on an aborted read, or when the stream is dropped.
Diagnostic formatters do not display wire values. These measures cannot erase
caller data, upstream temporaries, register copies, output scratch, or bytes
already copied by a recipient or transport. Dropping cannot be guaranteed
after a process abort or leak.

## Evidence

The pinned [Scaleway signing guide](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/access-control/aws4-signature.mdx)
specifies the algorithm. Its illustrative host reverses `nl-ams` and the
authorization example adds a header absent from the sample request; it is
not a self-contained known-answer test. Use the [pinned S3 endpoint table](https://raw.githubusercontent.com/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/api-clients/cli-tools-and-clients.mdx),
[Queues configuration](https://www.scaleway.com/en/docs/queues/api-cli/connect-aws-cli/)
and [Topics and Events configuration](https://www.scaleway.com/en/docs/topics-and-events/api-cli/connect-aws-cli/).

Scaleway documents [presigned downloads](https://www.scaleway.com/en/docs/object-storage/access-control/object-visibility-and-sharing/),
[clock skew](https://www.scaleway.com/en/docs/object-storage/troubleshooting/access-and-authentication/)
and [checksum algorithms](https://www.scaleway.com/en/docs/object-storage/reference-content/supported-checksums/).
These sources do not by themselves establish HEAD/PUT presigning or acceptance
of each aws-chunked profile. Keep those explicit compatibility paths out of
automatic product selection pending provider evidence. No live API was used.

Known answers use AWS's public synthetic examples for
[header signing](https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sig-v4-header-based-auth.html),
[presigning](https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sigv4-query-string-auth.html),
[signed chunks](https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sigv4-streaming.html)
and [trailer signing](https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sigv4-streaming-trailers.html).
AWS hosts remain rejected by the public entry points. The CRC32C example
tests only the published trailer-signature step; the implemented emitted
trailer is SHA-256. Independent Python standard-library fixtures check all
three service profiles, URL signatures, both seeds and the full encoded bodies.

Run `python3 scripts/check_scaleway_signing.py` with the locked dependencies
cached. It compares all nine fixture values before running the offline Rust
tests. Use `--show` to print the reference outputs without changing them.
Check the feature graph, MSRV, Clippy, rustdoc and target builds separately.
On `aarch64-unknown-none-softfloat`, Rust 1.101 warns about upstream SHA-2
NEON target features; the software backend passes without that warning:

```sh
RUSTFLAGS='--cfg sha2_backend="soft" -D warnings' cargo check --offline --locked -p cloud-sdk-scaleway --features sigv4 --target aarch64-unknown-none-softfloat
```
