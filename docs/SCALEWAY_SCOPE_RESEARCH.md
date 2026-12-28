# Scaleway Public Scope Research

**Evidence reviewed 2026-12-28.** This is the initial investigation, before
the [maintainer's decision](SCALEWAY_SOURCE_INVENTORY.md#december-scope-decision)
to include customer SDK-backed operations as experimental. No resource
requests, credentials, support contacts or tests against customer systems.

## Decision Summary

Of the **17 December candidates**, one API has explicit public-visibility
evidence but restricted product access (Artifact Registry), one is shared
model code rather than an HTTP service (Resource), and **15 remain unresolved
for direct customer HTTP use**. None of the 12 unlisted schemas is proven
private merely by its visibility flag. Separately, the September Reseller API
has an explicit replacement. These findings do not authorize any waiver.

| Evidence | Recommended treatment |
| --- | --- |
| Artifact Registry v1alpha1 | Inventory the public interface; preserve the private-beta access restriction. Do not equate public API visibility with open enrollment. |
| Resource v1 | Track as a shared Audit Trail model. No standalone operations found in the cited package. |
| VPC routes with next hop, Web Hosting control panels, Billing v2 budgets | Strong customer tooling evidence; direct HTTP status still needs confirmation. Do not silently drop them. |
| Other unlisted schemas, Billing electronic addresses, DataViz, VPS | Keep unresolved with the narrower questions below. No automatic exclusion, implementation claim or fallbacks. |
| September Reseller v1 | Superseded by Partner v1 for organization management; follow Partner's separate Billing guidance for consumption. |

## Baseline And Method

- Read-only [snapshot](../provider-drift/scaleway/inventory.json), observed
  2026-12-28 08:14:44 UTC, SHA-256
  `963ef77ba5af215dc8565289faf68315d56c04f6737ca597c1fad0e93cb96d43`.
  [API index](https://www.scaleway.com/en/developers/api) build `v1.9503.0`: 95 sources, 92 catalog entries,
  91 schemas, 1,544 operation entries. Of these, 76 operations belong to the
  12 unresolved unlisted schemas. Counts are discovery, not SDK coverage.
- Compared with the [September inventory](https://github.com/valkyoth/cloud-sdk/blob/6a2d5a9f080edc2ad71cada5f341ebbca91c59f6/provider-drift/scaleway/inventory.json)
  (2026-09-26, `v1.8872.0`), the [Data Orchestrator v1alpha2](https://www.scaleway.com/en/developers/api/data-orchestrator/v1alpha2/schema.yml)
  and [Search v1alpha1](https://www.scaleway.com/en/developers/api/search/v1alpha1/schema.yml) rows are new.
  [Generative consumption limits v1](https://www.scaleway.com/en/developers/api/generative-apis-consumption-limits/v1/schema.yml)
  moved from unlisted to listed. Reseller disappeared. These are catalog
  observations, not a transfer of the September approval to the new digest.
- Compared the [official Go SDK](https://github.com/scaleway/scaleway-sdk-go/tree/38737a87b19ff8b28890d249267979fbbcd2b663/api)
  at the snapshot revision with the schemas. Checked the
  [official documentation sources](https://github.com/scaleway/docs-content/tree/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05)
  (3,068 Markdown/MDX files, including changelogs) for relevant names and
  paths, then checked specific guides, releases and source changes. The
  versioned schema links below identify the snapshot records; live pages
  can change. Source links to GitHub files pin the reviewed revisions.
- [Scaleway's version policy](https://www.scaleway.com/en/developers/api#versions) distinguishes interface
  stability from product stability and allows versions to coexist. A public
  API can be restricted to eligible customers. An SDK method, CLI command,
  IAM permission, audit event, HTTP success or absence from a menu does not
  independently prove a supported, directly callable customer API. Here
  **unresolved** means a public HTTP commitment or explicit exclusion was
  not established, not that the service is unreachable.

## Unlisted Schemas

All 76 operations declare the `scaleway` API-key security scheme
(`X-Auth-Token`), including operations whose descriptions say otherwise.
That generated annotation is not proof of actual authentication behavior.
Only the next-hop route list and the control-panel list have matching
method/path pairs in the pinned generated Go files.

### 1. VPC v2: Private Network With NICs

**Unresolved, 2 reads.** The [schema](https://www.scaleway.com/en/developers/api/vpc/private-network-with-nics/v2/schema.yml)
defines `ListPrivateNetworksWithNics` and `GetPrivateNetworkWithNics`.
The [listed VPC v2 API](https://www.scaleway.com/en/developers/api/vpc/v2/schema.yml) has ordinary Private Network
reads. The [Instance v1 API](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml) has server-scoped
private NIC reads. Neither describes the expanded, regional network-with-NICs
view. Determine whether both expanded views are intended for customer clients;
do not infer equivalence by joining other APIs.

### 2. VPC v2: Routes With Next Hop

**Unresolved for direct HTTP, strong tool support, 1 read.** The
[schema](https://www.scaleway.com/en/developers/api/vpc/routes-with-nexthop/v2/schema.yml) defines
`ListRoutesWithNexthop`. The [documented CLI](https://www.scaleway.com/en/developers/cli/vpc) exposes `scw vpc route list`
with next-hop filters. Its [implementation](https://github.com/scaleway/scaleway-cli/blob/2aa90573dab3eab0794f8ade84a37b69f83857fe/internal/namespaces/vpc/v2/vpc_cli.go#L1893)
and the [Terraform routes data source](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/internal/services/vpc/routes_data_source.go#L160)
both use the [exact Go operation](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/vpc/v2/vpc_sdk.go#L3053).
The listed VPC route CRUD methods do not include an equivalent list.
Confirm whether the enriched list is a supported direct API or a tool-facing
view. Do not invent a list on the regular routes collection.

### 3. Managed PostgreSQL/MySQL v1: Encryption

**Unresolved, sensitive read, 1 operation.** The [RDB schema](https://www.scaleway.com/en/developers/api/managed-database-postgre-mysql/encryption/v1/schema.yml)
has `GetEncryptionKey` and a string field named `encryption_key`. It does
not establish whether this is key material or another representation.
The [official encryption-at-rest guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/managed-databases-for-postgresql-and-mysql/api-cli/setting-up-encryption-at-rest.mdx#L12)
documents enabling encryption on creation or upgrade, not reading that field.
[Key Manager v1alpha1](https://www.scaleway.com/en/developers/api/key-manager/v1alpha1/schema.yml) is a separate
service. Verify intended callers and response sensitivity before assigning
this read; it is not established to be metadata.

### 4. Domains v2beta1: Suggestions

**Unresolved, 1 read.** [ListSuggestions](https://www.scaleway.com/en/developers/api/domains-and-dns/suggestion/v2beta1/schema.yml)
proposes similar names. The [registration guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/domains-and-dns/how-to/register-internal-domain.mdx)
and [Registrar API](https://www.scaleway.com/en/developers/api/domains-and-dns/registrar/v2beta1/schema.yml)
cover availability checking, including `SearchAvailableDomains`. Checking
whether a name is available does not establish support for generating
alternatives. A separate SDK search operation is not this endpoint.


### 5. Web Hosting v1: Control Panel

**Unresolved for direct HTTP, strong tool support, 1 read.** The
[CLI reference](https://www.scaleway.com/en/developers/cli/webhosting)
documents `scw webhosting control-panel list`. Its
[implementation](https://github.com/scaleway/scaleway-cli/blob/2aa90573dab3eab0794f8ade84a37b69f83857fe/internal/namespaces/webhosting/v1/webhosting_cli.go#L550) calls the
[Go operation](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/webhosting/v1/webhosting_sdk.go#L3516) matching the
[unlisted list schema](https://www.scaleway.com/en/developers/api/webhosting/control-panel/v1/schema.yml).
The similarly named [SDK change 2808](https://github.com/scaleway/scaleway-sdk-go/pull/2808/files)
added a field to the **public offer** object, not public status for the
standalone list. Confirm the latter independently of
[ListOffers](https://www.scaleway.com/en/developers/api/webhosting/offer/v1/schema.yml).

### 6. Web Hosting v1: Dedibox

**Unresolved, 1 migration.** The [schema](https://www.scaleway.com/en/developers/api/webhosting/dedibox/v1/schema.yml)
describes `MigrateDediboxHosting`. The [migration guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/webhosting/how-to/migrate-webhosting-plan.mdx)
offers the Dedibox console and a Scaleway migration form. The listed
[Hosting API](https://www.scaleway.com/en/developers/api/webhosting/hosting/v1/schema.yml) has
`MigrateControlPanel`, not this cross-account migration. The supported
interactive migration does not establish a customer automation contract.

### 7. IAM v1alpha1: Unauthenticated

**Unresolved, 14 operations.** The [schema](https://www.scaleway.com/en/developers/api/iam/unauthenticated/v1alpha1/schema.yml)
describes access without authentication yet declares the API-key scheme
above. The [federation guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/iam/user-provisioning/set-up-identity-federation.mdx)
describes interactive SSO. The [IAM FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/iam/faq.mdx#L17) points
automation to applications and API keys. The [listed IAM API](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml)
covers configuring sign-in methods, SAML and SCIM. This does not publish the
login, MFA or session lifecycle as client APIs. Check SAML metadata and
organization discovery separately from the interactive flows. Do not equate
an identity-provider integration with permission to automate console login.

### 8. Account v3: ISO Code

**Unresolved, 2 reads.** The [schema](https://www.scaleway.com/en/developers/api/account/iso-code/v3/schema.yml)
lists countries and subdivisions. The [billing details guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/billing/billing-management/change-billing-information.mdx#L23)
describes country-specific forms. Neither the underlying ISO codes nor the
need for a country selector establishes a public Account lookup API.

### 9. Account v3: Organization

**Unresolved, 11 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/organization/v3/schema.yml)
mixes general information, support plans, billing, onboarding and lifecycle
changes. [IAM permission sets](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
distinguish organization read and management access; the
[support plan guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/support/configure-support-plans.mdx)
documents the console. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L30)
names 6 of the 11 operations as logged. That is event coverage, not an API
client contract. Split read access from changes and account closure; do not
substitute IAM or partner-scoped `GetOrganization` for Account v3.

### 10. Account v3: Unauthenticated

**Unresolved, 1 operation.** The [schema](https://www.scaleway.com/en/developers/api/account/unauthenticated/v3/schema.yml)
defines `ComputePasswordStrength`. The [password guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/change-password.mdx)
describes changing a password in account settings, not a service for
applications to assess passwords remotely. No direct-use or privacy terms for
this operation were established. Do not submit a password for discovery.

### 11. Account v3: Unauthenticated User

**Unresolved, 19 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/unauthenticated-user/v3/schema.yml)
covers account signup, login, recovery, validation and related ceremonies.
[Signup](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/setup-lifecycle/create-an-account.mdx) and
[recovery](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/recover-a-lost-password.mdx)
are documented user journeys. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L39)
names 12 of these operations. Neither logging nor user-facing support
establishes third-party automation or resolves the security contradiction.
The [train boundaries](scaleway-commit-plan.md#outside-the-provider-api-claim)
exclude console automation absent an explicit programmatic contract.

### 12. Account v3: User

**Unresolved, 22 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/user/v3/schema.yml)
mixes profile, preferences, memberships and subscriptions with credentials,
MFA and phone verification. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L16)
names 14 of these operations. The [MFA guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/use-2fa.mdx)
covers the console. The public IAM v1alpha1 user-management operations have
different paths and principals. Confirm the profile and organization reads
separately rather than assigning the entire schema to interactive use.


## SDK-Only Candidates

### 13. Artifact Registry v1alpha1

**Public interface, restricted product.** The 2026-12-17
[visibility change 3843](https://github.com/scaleway/scaleway-sdk-go/pull/3843) explicitly makes
the API public. The 2026-12-18 [Go SDK v1.44.0 release](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.44.0)
independently describes it as public, and [CLI v2.69.0](https://github.com/scaleway/scaleway-cli/releases/tag/v2.69.0)
documents the hierarchy. The [beta program](https://www.scaleway.com/en/betas/#artifact-registry)
places the product under **Private Beta**, with selected enrollment; the
[Containers FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/serverless-containers/faq.mdx#L195) also points there.
Public interface visibility and customer eligibility answer different questions.

The [pinned code](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/artifactregistry/v1alpha1/artifactregistry_sdk.go#L925)
contains 18 regional requests under `/artifact-registry/v1alpha1`: 5 registry,
5 namespace, 3 repository and 5 artifact/tag operations. This is a genuine
catalog omission, not an alias for Container Registry v1. Add an explicit
source/owner review, preserve the access restriction and check the separate
OCI compatibility surface. Do not promise general availability or assume
the existing distribution adapter covers it.

### 14. Billing v2

**Unresolved for direct HTTP; split the 16 global requests.**

- **11 budget, alert and notification operations.** The [Go change 3134](https://github.com/scaleway/scaleway-sdk-go/pull/3134)
  adds v2 billing alerts. The [CLI reference](https://www.scaleway.com/en/developers/cli/billing),
  [Terraform budget resource](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/docs/resources/billing_budget.md),
  [BillingManager permission](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
  and [alert guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/billing/finops/use-billing-alerts.mdx) support customer
  budget management. The [Go client](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/billing/v2/billing_sdk.go#L454)
  uses `/billing/v2`. This is strong evidence for the capability, not a
  published direct HTTP specification for all 11 methods.
- **5 electronic-address operations.** [Change 3266](https://github.com/scaleway/scaleway-sdk-go/pull/3266)
  and the [pinned electronic billing client](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/billing/v2/billing_sdk.go#L719)
  establish a distinct `electronic-address` collection. Do not extend
  permissions or support claims for alerts to these operations.

Neither [Billing v2beta1](https://www.scaleway.com/en/developers/api/billing/v2beta1/schema.yml) nor
[FinOps v2beta1](https://www.scaleway.com/en/developers/api/billing_finops/v2beta1/schema.yml) contains these
collections. No evidence that one track replaces the other. Seek a v2
contract for each group before assigning fields or claiming coverage.

### 15. DataViz v1alpha1

**Customer SDK workflow documented; direct HTTP status unresolved.**
[Go SDK v1.40.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.40.0)
(2026-11-23) introduces managed Grafana deployments and a provisioning
example; [v1.41.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.41.0)
(2026-11-30) adds certificate deletion. [CLI v2.66.0](https://github.com/scaleway/scaleway-cli/releases/tag/v2.66.0)
also enables DataViz. The [pinned client](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/dataviz/v1alpha1/dataviz_sdk.go#L1027)
has 19 regional requests for deployments, versions, node types, endpoints,
users and certificates. This is not just access to a Cockpit dashboard.
Establish eligibility and an authoritative direct contract before folding
it into any observability checkpoint.

### 16. Resource v1

**Shared model, not an omitted service at this revision.** The entire
[generated file](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/resource/v1/resource_sdk.go#L41) defines
`ResourceType`, its values and conversion helpers. No request path, service
client or HTTP method is defined. The [Audit Trail import](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/audit_trail/v1alpha1/audit_trail_sdk.go#L17)
and [typed resource field](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/audit_trail/v1alpha1/audit_trail_sdk.go#L1784)
identify the consumer. Associate enum review with Audit Trail v1alpha1.
[Search v1alpha1](https://www.scaleway.com/en/developers/api/search/v1alpha1/schema.yml) is the separately
cataloged resource search interface. This is evidence about the package,
not proof that no resource service can exist in the future.

### 17. VPS v1

**Customer SDK workflow documented; direct HTTP status unresolved.**
[Go SDK v1.40.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.40.0)
introduces VPS management and shows server listing. The
[pinned client](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/vps/v1/vps_sdk.go#L505) contains 12 global requests under
`/vps/v1` for servers, lifecycle, offers, OS and locations.
The [Dedibox VPS FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/dedibox-vps/faq.mdx#L112) documents management
through the Dedibox console. A commercial VPS product and an SDK example
do not establish the same account entitlement, wire contract or replacement
for Dedibox v1. Confirm the VPS API audience separately from both Instances
and Dedibox dedicated servers.


## 18. September Reseller v1

**Superseded; not a conclusion based on disappearance.** The 2026-09-26
[archived schema](https://github.com/valkyoth/cloud-sdk/blob/6a2d5a9f080edc2ad71cada5f341ebbca91c59f6/provider-drift/scaleway/sources/a506856983c5b86e29353faececaa78fa0081e43b3f3b4f7cbd516d406abbf07.gz)
(original [Reseller v1 URL](https://www.scaleway.com/en/developers/api/reseller/v1/schema.yml), build
`v1.8872.0`) explicitly deprecates the API and names Partner as its
replacement in `info.description`. Seven organization methods also direct
readers to Partner. The [December Partner v1 schema](https://www.scaleway.com/en/developers/api/partner-api/v1/schema.yml)
contains the same seven operation IDs: list, create, get, update, lock,
request admin role and unlock. Access remains for official partners only.

The eighth method, `ListConsumptions`, is not on Partner. Its old summary
does not carry the individual deprecation notice. The parent API notice
still applies and Partner's introduction routes consumption and expense
monitoring to [Billing](https://www.scaleway.com/en/developers/api/billing). Review
`GET /billing/v2beta1/consumptions` and FinOps charges for the intended
organization filters, periods and invoice semantics. No identical reseller
aggregation, transparent retry, field equivalence or shutdown date is implied.

## Beyond Family Matching

The snapshot's five SDK-only names are not a complete operation comparison.
Across all 65 `*_sdk.go` files under the pinned Go SDK's `api/`, I compared
each literal HTTP `Method` and constructed `Path` with all 1,544 schema
operations. Variable segments on both sides were replaced with one generic
placeholder; method, version, locality and literal segments were retained.
All 1,657 generated request definitions matched that construction pattern:
1,449 matched the snapshot, 208 did not. This checks route shape, not
parameter equivalence, handwritten helpers, admission or availability.
The 208 comprise the 65 requests above and **143 more in cataloged families**:

| Family and source | Count | Review finding, not an automatic addition |
| --- | ---: | --- |
| [Load Balancer v1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/lb/v1/lb_sdk.go#L7119) | 54 | 53 regional methods are superseded: the [2023-05-22 notice](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/changelog/may2023/2023-05-22-load-balancers-deprecated-regional-api-is-deprecated.mdx) directs clients to the zoned API. The separate [zoned IPAM transfer](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/lb/v1/lb_sdk.go#L5394) is not covered by that decision. |
| [Dedibox v1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/dedibox/v1/dedibox_sdk.go#L7787) | 53 | 38 RPN, RPN-SAN and RPN-group requests, 8 IPv6, 6 invoice/refund and 1 order-eligibility check. Confirm the direct API boundary for linked accounts; the [listed server API](https://www.scaleway.com/en/developers/api/dedibox/v1/schema.yml) does not cover these groups. |
| [Edge Services v1beta1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/edge_services/v1beta1/edge_services_sdk.go#L3269) | 12 | Stage lookups, VPC endpoints and validation helpers. Confirm management methods separately from console checks. |
| [IAM v1alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/iam/v1alpha1/iam_sdk.go#L4721) | 7 | Token, SAML parsing and authenticator methods. Distinct from the 14 unlisted IAM operations. Do not infer direct automation support. |
| [Instance v1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/instance/v1/instance_sdk.go#L4708) and [v2alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/instance/v2alpha1/instance_sdk.go#L4806) | 3 + 1 | Unexported server setter and two block migration requests ([documentation hidden](https://github.com/scaleway/scaleway-sdk-go/pull/2058)); separately, Spot start is explicitly documented in [CLI v2.69.0](https://github.com/scaleway/scaleway-cli/releases/tag/v2.69.0). Prioritize the latter for direct-API confirmation. |
| [Jobs v1alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/jobs/v1alpha1/jobs_sdk.go#L1191) and [v1alpha2](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/jobs/v1alpha2/jobs_sdk.go#L1732) | 2 + 2 | Resource and limit discovery in each version. Do not collapse versions. |
| [Secret Manager v1beta1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/secret/v1beta1/secret_sdk.go#L1315) | 3 | Browse, tag and type listings; distinguish from ordinary secret listing. |
| [Domain v2beta1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/domain/v2beta1/domain_sdk.go#L5773) | 2 | Search and console search, neither the suggestions path nor evidence for it. |
| [Kubernetes v1](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/k8s/v1/k8s_sdk.go#L3488) | 2 | Node metadata and external-node authentication. Establish intended node versus application callers. |
| [Autoscaling v1alpha2](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/autoscaling/v1alpha2/autoscaling_sdk.go#L1215) | 1 | `ListLogs` is marked deprecated in Go. No shutdown or replacement established by that annotation alone. |
| [VPC v2](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/vpc/v2/vpc_sdk.go#L2219) | 1 | Custom route propagation enablement. [Terraform's VPC reference](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/docs/resources/vpc.md#L29) deprecates the setting for new VPCs. The [routing guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/vpc/reference-content/understanding-routing.mdx#L77) distinguishes VPCs already using routing before 2025-07-01. |

Do not label the remaining 90 requests public or private as a group.
An example of why cross-checking is necessary: the [Audit Trail list](https://www.scaleway.com/en/docs/audit-trail/reference-content/adt-supported-endpoints/)
still includes Public Gateway v1, while the [product FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/public-gateways/faq.mdx#L29)
specifically dates its removal to 2025-11-03 and
[Go v1.43.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.43.0)
records the move to v2.


## Additional HTTP Surfaces

These are documented provider interfaces missing from the **central
control-plane comparison**. Verify that the separate protocol inventory
covers them or records an explicit boundary; this note did not inspect a
newer data-plane lock.

- **IAM SCIM provisioning.** [Scaleway's supported features](https://www.scaleway.com/en/docs/iam/user-provisioning/manage-users-with-scim/)
  include user creation, updates, locking, unlocking and deletion, groups
  and membership changes, but not nested groups. The IdP uses a separate
  base URL and token. This is different from the listed IAM operations
  for configuring SCIM and managing tokens. [RFC 7644](https://www.rfc-editor.org/rfc/rfc7644)
  describes the HTTP protocol; do not assume every standard operation or
  arbitrary third-party client is supported. Decide the IdP-only integration
  boundary explicitly.
- **Instance-local Metadata API.** The [Instance user-data reference](https://www.scaleway.com/en/developers/api/instance/user-data)
  and [cloud-init guide](https://www.scaleway.com/en/docs/instances/how-to/use-cloud-init/)
  document guest-local HTTP access distinct from remote control-plane
  user-data operations. It is not a public Internet authority. Record as a
  guest-local integration or a separate scope decision, never implicit
  metadata discovery or a fallback for credentials.
- **Counterexample: PostgREST.** The [Serverless SQL guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/serverless-sql-databases/api-cli/postgrest-row-level-security.mdx#L60)
  directs the user to install PostgREST. That example is not evidence for a
  Scaleway-operated REST query endpoint.

For unresolved groups, the useful evidence would be a provider statement
naming the audience, version and supported methods, any enrollment limits,
and any replacement or retirement date. Prioritize the restricted Artifact
Registry source, high-confidence tool-backed operations, and the large
Dedibox discrepancy. Preserve the evidence and ambiguity until reviewed;
no contact was made on the maintainer's behalf.
