# Scaleway Edge Services

Enable `control`. The 61 operations in
`cloud_sdk_scaleway::control::edge_services::v1beta1::api` use the global
Scaleway authority. The [pinned public schema](https://www.scaleway.com/en/developers/api/edge-services/v1beta1/schema.yml)
and the repository's [experimental supplement](../provider-drift/scaleway/experimental/edge_services.v1beta1.Api.openapi.json)
describe distinct operations. Only the latter require `Intent::experimental()`.
Neither constitutes a stability guarantee. No alternate SDK runs at dispatch.

## Preparation

Use the operation's `route(Locality::Global)` and a trusted `ControlClient`.
`ListNodes` and `ListPlans` require `AccountScope::Unscoped`. This is a scope
decision, not anonymous dispatch. Otherwise choose a project or organization
and project. Supply the matching project on lists and searches that offer
`PROJECT_ID`. The SDK does not broaden a missing filter to all accessible
projects. Check ownership independently for ID-only routes before sending.

For reads use `Intent::default()` with `.sensitive()` for protected operations
(including billing, stages, private networks, rules and purge history).
For all changes, including provider-side validation calls, also use
`.edge(project, &change)`. The newest product decision replaces the previous
one. `CheckPEMChain`, `CreateTLSStage` and `UpdateTLSStage` require the
sensitive opt-in too. Confirm the full prepared request privately and separately
review the appropriate mutation, destructive and/or billable permit.

For example, prepare a cache stage against an independently approved pipeline
and backend. The observed and reviewed IDs should come from different trust
decisions; never blindly approve the request's inputs.

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{ProjectId, ResourceId};
# fn prepare_cache<T: BoundTransport>(
#     client: &ControlClient<'_, T>, project: ProjectId<'_>,
#     pipeline: &str, backend: &str, approved_pipeline: ResourceId<'_>,
#     approved_backend: ResourceId<'_>,
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{EdgeChange, EdgeConfig, EdgeStage, Intent};
use cloud_sdk_scaleway::control::edge_services::v1beta1::api::CreateCacheStage;

let request = CreateCacheStage::request(pipeline, "60s")?
    .with(CreateCacheStage::BACKEND_STAGE_ID, backend)?
    .with(CreateCacheStage::INCLUDE_COOKIES, false)?;
let change = EdgeChange::CreateStage(approved_pipeline, EdgeConfig::Cache {
    next: Some(EdgeStage::Backend(approved_backend)),
    ttl: Some("60s"),
    cookies: Some(false),
});
let prepared = client.prepare(&request, Intent::default().edge(project, &change))?;
# let _ = prepared;
# Ok(())
# }
```

`UpdateBackendStage::request(backend_id, pipeline_id)` requires both IDs.
Approve it with `EdgeChange::UpdateBackendIn`. Other stage updates take
`EdgeChange::UpdateStage`. A link-only patch is different from replacing a
certificate, editing cache policy or disabling the firewall. Keep borrowed
records, slices of object references and their review evidence alive through
execution.

Use `Prepared::inspect` without printing its arguments. Call `review` with the
exact cost and remote-state decision and a short-lived permit. Authorize once,
then select `execute_blocking`, `execute_async` or `execute_local_async`.
Preserve the dispatch handle across cancellation. A checked 200 may still fail
decoding after a change was applied. Re-read state and reconcile uncertainty
before a new decision. There are no implicit retries, compensating deletes,
follow-up deployments, polls, redirects or cross-project fallbacks.

## Staged changes

1. Review the current subscription, plan limits, dependencies and authorization.
   Selecting or deleting a plan is separate from changing the pipeline. Inspect
   typed monetary units and nanos, not rounded floating point amounts.
2. Read the pipeline and inventory its current heads and downstream resources.
   Work backwards from the backend. Cache forwards to backend, WAF or route;
   route forwards to backend or WAF; WAF forwards to backend. TLS forwards to
   cache, route, WAF or backend. DNS forwards to TLS, cache or backend. Confirm
   all referenced resources are in the same pipeline and ready. The experimental
   `ListPipelinesWithStages` checks that each returned forwarding link resolves
   in the same pipeline's matching stage collection (up to 256 per kind).
   Single-stage responses expose only one side of a link; ID checks cannot
   establish remote ownership.
3. Check certificate coverage, domain control, firewall policy, cache isolation,
   backend reachability and private-network membership. Provider validation
   endpoints are explicit calls: inspect `IS_VALID`, not just the HTTP status.
4. Publish using `AddHead` or `SwapHead` with the exact current and replacement
   DNS IDs. Re-read `ListHeadStages` and `GetPipeline`. A previous read is not a
   lock. Never assume that configuring a stage and attaching it are atomic.
5. On partial deployment, retain the previous graph for reconciliation. Confirm
   live traffic before detaching an old head. Only delete stages known to be
   unused. Separately review certificate revocation, expired secrets, DNS
   records and dependent resources. A 204 does not prove cascade or cleanup.

```rust
# use cloud_sdk_scaleway::control::{ContractError, ControlResponse};
# use cloud_sdk_scaleway::control::edge_services::v1beta1::api::GetPipeline;
# fn ready(response: &ControlResponse<GetPipeline>) -> Result<bool, ContractError> {
use cloud_sdk_scaleway::control::EdgeDeployment;
let state = response.data()?.edge_deployment()?;
Ok(state == EdgeDeployment::Ready)
# }
```

Only explicit `ready` with an empty issue list reports `Ready`. An omitted
issue list or unknown status is not evidence of success. Inspect protected
pipeline errors and stage states separately. `edge_purge_state()` similarly
distinguishes `Done` from pending, failure and unknown results; it never
reissues a purge.

## Boundaries

The following conservative SDK limits are not service quotas:

- Origins are typed Scaleway buckets, load balancers (up to 32 distinct
  frontends), containers or functions. A domain is an authorized lower-case
  DNS name, not a URL, IP literal, port, userinfo, header block or wildcard.
  DNS configuration accepts at most one custom name. Enabling wildcard
  coverage also requires an explicit TLS link and a reviewed eligible plan
  and wildcard certificate. No DNS resolution or outbound origin request
  occurs in the SDK. No origin credential or arbitrary forwarding header
  field is provided by this schema. Never put credentials into a domain,
  purge URL, rule or description. Control credentials stay bound to the
  Scaleway authority. Treat returned node IPs and URLs as data only.
- Choose managed issuance or 1 to 16 distinct regional Secret Manager
  references. Prefer references for `CheckPEMChain`. Inline checks admit
  certificate-only PEM framing (64 KiB, up to 8 blocks of 16 KiB decoded
  each), not keys. Framing and Base64 checks do not prove trust, validity
  or a hostname match. Protect caller storage and any inspection copies.
- Cache lifetimes use positive protobuf durations up to 365 days. Enabling
  cookie caching can share private content. Verify isolation independently.
  `PurgeAssets` binds 1 to 256 distinct literal absolute paths or HTTPS URLs
  with paths (2,048 bytes each; no glob, escapes, traversal or fragment).
  Verify each belongs to this pipeline. `PurgeAll` is a separate decision.
- Review all first-match rules, destinations and order. The SDK bounds
  changes at 100 rules and each host or path regex at 1,024 bytes. It does
  not run the expressions. A catch-all must be last in the submitted batch.
  Review the existing rule positions before `AddRules` and specify exactly
  one `Before` or `After` anchor. The insertion receipt must contain the
  ordered batch starting at the old position for `Before` or the next
  position for `After`. Verify unaffected routes separately. Use `ReplaceRules`
  for the entire ordered list or `ClearRules` for an explicit
  empty list. WAF levels are 1 to 4, with up to 100 distinct nonzero rule
  exclusions. `SetEndpoints` replaces up to 256 distinct private endpoint
  IDs; `ClearEndpoints` alone permits disconnection of the entire set.
- For paged calls, start at page 1, request at most 100 records, and feed
  `response.page()` evidence into the [same scoped traversal](SCALEWAY_PAGINATION.md).
  Never advance by the requested count when the actual count differs.
  Unpaginated nodes, plans and rule lists require exact body totals.

## C8 migration

`ControlClient::list_edge_nodes` and its async variants are the earlier
prototype for the **same** `GET /edge-services/v1beta1/nodes` as generated
`ListNodes`. Choose one path, never both or as a fallback. The prototype
returns `EdgeNodes` with parsed IPs and uses a 524,288-byte incremental
decoder. The generated path uses the shared bounded control JSON policy
and typed `Node::IP` fields. Both require an unscoped global account, a
numeric matching total, and at most 4,096 IPv4 or IPv6 addresses. Migrate
callers using `ListNodes::request()`, the read permit and `Observed::inspect`.
The prototype is not a second catalog operation.
