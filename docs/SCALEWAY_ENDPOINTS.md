# Scaleway resource and endpoint policy

This is a routing boundary, not a catalog of implemented operations. It does
not fetch a URL, send an HTTP request, sign data, read credentials, infer IAM
permissions or prove that a resource belongs to a project. No feature or
allocator is needed. The provider reuses the neutral SDK's endpoint, request
target, scope and snapshot-encoding contracts.

## Bind a control request

1. The operation ledger supplies its **wire product slug**, exact version and
   locality allowlist. Use the first path segment, e.g. `vpc-gw`, not the
   OpenAPI family `vpc_gw` or the SRN product `public-gateway`.
2. Select an explicit `AccountScope` and `Locality` from trusted caller intent.
   An absent project or organization means forbidden, not "any".
3. Use `ControlPlane::new` to intersect the operation's `LocalityPolicy` with
   the service/version ceiling. No request parameter, response, unknown enum
   or hostname may supply the operation allowlist. In particular, do not
   derive it from the caller's requested locality. Empty lists deny all.
4. Build the tail with typed segments, or supply an independently prepared
   neutral `RequestTarget`. Bind the exact target. Pass the resulting
   destination's `service()`, `policy()` and `authentication(...).policy()`
   into the provider's prepared-request policy. Verify the actual transport
   and independently admitted credential scope **before** accessing a secret.

```rust
use cloud_sdk::{authentication::AuthenticationScope, service_id, transport::BoundTransport};
use cloud_sdk_scaleway::{
    endpoint::{ControlPlane, Destination, EndpointError},
    identity::{AccountScope, ApiVersion, Locality, LocalityPolicy, ProjectId, ResourceName, Zone},
};

fn check_servers(
    project: ProjectId<'_>,
    zone: Zone,
    allowed_zones: &[Zone],
    transport: &impl BoundTransport,
    credential: AuthenticationScope<'_>,
) -> Result<(), EndpointError> {
    let control = ControlPlane::new(
        service_id!("instance"), ApiVersion::V1, Locality::Zonal(zone),
        LocalityPolicy::Zones(allowed_zones),
    )?;
    let dst = Destination::control(control, AccountScope::Project(project))?;
    let collection = ResourceName::new("servers").map_err(|_| EndpointError::RouteMismatch)?;
    let mut target_bytes = [0; 128];
    let request = dst.bind(control.target(&[collection], None, &mut target_bytes)?)?;
    request.verify(transport, credential, &mut [0; 512])
}
```

All control bases are exactly `https://api.scaleway.com`, effective port 443,
base path `/`. Paths begin with `/{service}/{version}`, optionally followed by
`/regions/{region}` or `/zones/{zone}`. No host is derived from a control
locality. Versions include pre-GA suffixes. The route ceiling is the union of
supported path parameter enums in the [December v1.9516.0 inventory](SCALEWAY_SOURCE_INVENTORY.md)
and reviewed experimental supplements. The VPC next-hop list is bounded
to the four VPC v2 regions; Artifact Registry alpha is Milan-only.
This excludes the separate AI server, unlisted-only, private and superseded rows.
The listed MNQ `ConsoleApi/GetProtocols` read lacks a region enum: its
upper bound is the documented MNQ pair. A `ConsoleApi` name alone neither
admits nor excludes an operation. Individual operations can have narrower
localities, as on Apple silicon. Recheck these limits on ledger refresh.

`ControlPlane::target` uses nonempty unreserved segments and an optional
`CanonicalQuery`; `Destination::bind` checks the routing prefix and explicit
account path slots, plus `project`, `project_id`, `organization` and
`organization_id` query fields on every route. Duplicate
scope aliases fail. Operations must still validate their method, exact
template and fields, including required filters, resource identifiers,
body project IDs, headers, cross-resource references and any other selectors.
No raw provider-link query or form query is admitted by this boundary.
The neutral target cap is 8192 bytes. Only the returned slice is initialized;
do not log, sign or send the unused tail of caller storage.

## Data destinations

Each constructor requires an explicit project. Official HTTPS origins use
port 443 and root bases. Regional data routes produce a neutral
`RegionDerived` policy; the serverless AI origin is `Fixed`.

| Constructor | Official host | Routing restrictions |
| --- | --- | --- |
| `Destination::s3` | `s3.{region}.scw.cloud` | Paris, Amsterdam, Warsaw, Milan. Select `S3Address::Regional` for service root, `Path(bucket)` for the first segment or `VirtualHosted(bucket)` for one prefix label. Dotted buckets require path style. |
| `Destination::sqs` | `sqs.mnq.{region}.scaleway.com` | Paris and Amsterdam. Root or an exact project queue path. |
| `Destination::sns` | `sns.mnq.{region}.scaleway.com` | Paris and Amsterdam. Root, never a subscription callback. |
| `Destination::registry` | `rg.{region}.scw.cloud` or **`rg.it-mil.scw.eu`** | Paris, Amsterdam, Warsaw use the first form. Milan uses the second. Bind one namespace and distribution v2, not the registry management API. |
| `Destination::cockpit` | `{id}.{kind}.cockpit.{region}.scw.cloud` | Paris, Amsterdam, Warsaw. Kind is `metrics`, `logs`, `traces` or `alertmanager`. Use the source or alert manager UUID, not the project UUID. |
| `Destination::generative` | `api.scaleway.ai` | Serverless bearer only. Explicit `/{project_id}/v1/...` or deliberately configured `DefaultProject` for `/v1/...`, including `/v1/models`. No silent fallback. |

Control-plane availability does not follow from these data-plane rules.
For example, Milan distribution support does not widen the locked registry
management API. The listed `GET` and `PATCH` operations on
`/generative-apis/v1/consumption-limits` use the global control authority
and `X-Auth-Token`, not `Destination::generative`. Dedicated deployment URLs,
website endpoints, Grafana links and other returned application addresses
are not supported credential authorities.

## Identity and provenance

- `ProjectId`, `OrganizationId` and UUID `ResourceId` are distinct non-nil,
  lowercase hyphenated UUID types. `ResourceName` admits one bounded ASCII
  segment, not a path. Resource-specific validation remains mandatory.
- `Srn::parse` uses the [Scaleway SRN reference](https://www.scaleway.com/en/developers/api#scaleway-resource-names)
  and its reviewed product/kind pairs. The partition is `scw.eu`, not a
  general DNS suffix policy. `verify_scope` compares service, exact resource
  locality, parent and leaf kind. Compare the complete SRN to check the ID.
  Some SRNs include a project parent (for example Cockpit Grafana), but
  a valid SRN does not prove project membership. Bucket and object SRNs
  are global even though S3 HTTP endpoints are regional. Only canonical unreserved names,
  slash-delimited object keys without empty/dot segments, and positive
  decimal secret revisions are supported here. The parser caps SRNs at 2048
  bytes and object keys at 1024. Do not normalize other keys to fit this subset.
- `MessagingArn::parse` accepts the separate `arn:scw` namespace for queues,
  topics and subscriptions. `verify_messaging_scope` checks project, region
  and service; also compare the expected resource. To check a QueueUrl,
  prepare the expected path with `queue_target(name, scratch)` on the selected
  SQS destination. Do not extract the expected name or project from the URL.
- `Destination::authentication` writes an internal audience into caller
  storage. It binds partition, official/custom provenance, exact locality,
  credential family, version or path mode as applicable, and any selected
  bucket, registry namespace or Cockpit ID/kind. The neutral policy requires
  provider, service, exact endpoint, audience, organization (account) and
  project (tenant) as selected. Keep the scope made at credential admission;
  **never regenerate a credential's scope from an incoming operation.**
  Verify credential family, expiry, generation and operation intent separately.
  The audience is not a header or signing key. `Audience::signing_service`
  returns only the S3, SQS or SNS service name; use the bound region.
- The operator must independently establish project associations, especially
  for resources with no project in the wire URL and for an AI default project.
  A matching URL cannot attest ownership. Caller-provided scope buffers
  contain metadata, not secrets; handle them as private and clear them when
  reusing across trust boundaries. Host scratch of 253 bytes and audience
  scratch of 512 bytes cover the admitted domains.

### Custom origins

`with_custom_origin` requires a neutral `AcknowledgedCustomEndpoint` and
`CustomEndpointAcknowledgement::trusted_operator_configuration()`. A custom
endpoint is a **credential destination**. Never select one from tenant-controlled
input, a response, a challenge, a redirect or an untrusted configuration file.
Use canonical lowercase multi-label ASCII DNS, HTTPS, explicit effective
port and root base. IP literals, numeric top-level labels, IDNA A-labels,
provider domains, userinfo, trailing dots and non-root bases are excluded.
The operator is responsible for DNS, TLS and network policy. A virtual bucket
must remain the first host label. Use a distinct credential binding; no
fallback between official and custom policies is provided.

### Returned URLs

`ReturnedUrl` is a borrowed, redacted, comparison-only view:

- `verify_base(expected_destination)` admits an exact origin and no target
  beyond an optional root slash.
- `verify_target(expected_bound_target)` also requires the exact path and
  query bytes, including order and absence versus empty. Noncanonical
  default ports, fragments, userinfo, escaped separators in paths and
  relative links are not normalized into valid destinations.
- Even on success, use only the independently built destination and target.
  There is no conversion from returned URL to transport policy. Do not
  automatically follow links, forward credentials, fetch remote inputs or
  treat a matching origin as an approved challenge, pagination or upload URL.
  Opaque, signed, one-time and unsupported URLs remain protected response
  data; the caller owns the backing bytes and cleanup.

### Source notes

The control schema inventory and API index above are the control and SRN
baseline. Data-plane source references are pinned to Scaleway documentation
revision `df311cdabe774a10d7d621c132aaf8df4dee892c`:

- [Object Storage endpoints](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/concepts/glossary.mdx)
  and [bucket addressing](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/object-storage/buckets/create-a-bucket.mdx).
- [Queues](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/queues/api-cli/connect-aws-cli.mdx)
  and [Topics and Events](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/topics-and-events/api-cli/connect-aws-cli.mdx).
  The locked MNQ schemas identify the two regions. The official Terraform
  provider's [ARN helpers](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/helpers_mnq.go)
  and [queue fixture](https://github.com/scaleway/terraform-provider-scaleway/blob/v2.62.0/internal/services/mnq/testdata/sqs-queue-basic.cassette.yaml)
  corroborate the `project-{uuid}` account spelling. These are comparison
  evidence, not live service qualification or a grant of operation support.
- [Registry host exception](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/container-registry/how-to/push-images.mdx)
  and [Cockpit HTTP endpoint table](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit/reference-content/cockpit-supported-endpoints.mdx).
  No gRPC transport is implied.
- [Generative API](https://www.scaleway.com/en/developers/api/generative-apis)
  server, paths and default-project prose in the locked v1 schema. This
  endpoint is not a guarantee of inference residency in a particular region.
