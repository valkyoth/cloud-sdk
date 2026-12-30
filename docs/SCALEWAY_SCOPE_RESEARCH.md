# Scaleway Public Scope Research

**Evidence reviewed 2026-12-30.** The [maintainer's decision](SCALEWAY_SOURCE_INVENTORY.md#december-scope-decision)
admits reviewed customer SDK operations as experimental. The sections below
distinguish that SDK decision from the evidence for direct HTTP support.
No resource requests, credentials, support contacts or customer tests.

## Decision Summary

The December inventory has **17 candidates**: 12 unlisted schemas and five Go packages
absent from the catalog. All have a [reviewed disposition](../scripts/scaleway_scope.py)
for this snapshot. The raw lock still says `unresolved`; it records discovery,
not the effective policy. The [ledger](SCALEWAY_COVERAGE.md) assigns operations,
not blanket family access. An unlisted interface is not necessarily private.

| Candidates below | Approved treatment |
| --- | --- |
| 1, 3, 4, 6-12 | Ten schemas, 74 `unlisted-only` operations. Monitor drift; no callable bindings. |
| 2, 5 | Two experimental reads: [VPC next-hop routes](SCALEWAY_VPC.md) (C30) and [Web Hosting control panels](SCALEWAY_HOSTING.md#experimental-panels) (C61). |
| 13 | [Artifact Registry](SCALEWAY_IMAGES.md) (C28): 18 experimental requests. Public alpha interface, restricted enrollment. |
| 14, 15, 17 | [Billing v2](SCALEWAY_COMMERCIAL.md#experimental-billing-v2) (16, C17), DataViz v1alpha1 (19, C64) and [VPS v1](SCALEWAY_DEDICATED.md) (12, C39-40): experimental customer operations. |
| 16 | Resource v1: shared Audit Trail model, no standalone HTTP operation. |

These candidates account for 67 experimental operations. Another 75 come
from the [operation comparison](#beyond-family-matching) within cataloged
families. The 142 experimental contracts are not a promise of availability,
account eligibility or provider support for direct HTTP clients.

The [two additional HTTP surfaces](#additional-http-surfaces) have different
callers and are outside both the generated-route comparison and the current
executable denominator. They are not two more unresolved C1 candidates.

## September Follow-ups

The [historical allowance](../provider-drift/scaleway/followups.json) names
**20 candidates**, not 17. It applies only to the September lock. Thirteen
recur: the 12 unlisted schemas above and Billing v2. The other seven are:

| September candidate | December evidence and disposition |
| --- | --- |
| Reseller v1 | [Explicitly superseded](#18-september-reseller-v1). Partner handles organization operations; no consumption alias. |
| Generative consumption limits v1 | Now listed. Two global control operations, separate from bearer-authenticated model execution. |
| Search v1alpha1 | Now listed: [SearchResources](SCALEWAY_ACCOUNT.md), C14. |
| Autoscaling v1alpha1, DocumentDB v1beta1, IPAM v1alpha1 | [Go v1.42.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.42.0) records removal because these products or versions are no longer served. Use the separate Autoscaling v1alpha2 and IPAM v1 contracts. Do not infer a DocumentDB alias. |
| Public Gateway (`vpc_gw`) v1 | [Go v1.43.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.43.0) removes the deprecated package. Use [v2](SCALEWAY_GATEWAYS.md), not a v1 fallback. |

The [archived release notes](../provider-drift/scaleway/sdk/sources/a03436b6459c3846adad5b26041c7ef6623a900692a85116adc4f8488f8739ed.gz)
and the two pinned Go trees distinguish actual removals from missing menu
entries. Artifact Registry, DataViz, Resource and VPS are new December
candidates. A changed digest requires a new comparison, not this allowance.

## Baseline And Method

- Read-only [snapshot](../provider-drift/scaleway/inventory.json), observed
  2026-12-30 13:51:32 UTC, SHA-256
  `50f6f76ea711138033f23c770c3959cb09c3d57a42f79de874865ef400d57664`.
  [API index](https://www.scaleway.com/en/developers/api) build `v1.9523.0`: 95 sources, 92 catalog entries,
  91 schemas, 1,544 operation entries. Of these, 76 operations belong to the
  12 unlisted schemas. Counts are discovery, not SDK coverage.
- Compared with the [September inventory](https://github.com/valkyoth/cloud-sdk/blob/6a2d5a9f080edc2ad71cada5f341ebbca91c59f6/provider-drift/scaleway/inventory.json)
  (2026-09-26, `v1.8872.0`), the [Data Orchestrator v1alpha2](https://www.scaleway.com/en/developers/api/data-orchestrator/v1alpha2/schema.yml)
  and [Search v1alpha1](https://www.scaleway.com/en/developers/api/search/v1alpha1/schema.yml) rows are new.
  [Generative consumption limits v1](https://www.scaleway.com/en/developers/api/generative-apis-consumption-limits/v1/schema.yml)
  moved from unlisted to listed. Reseller disappeared. These are catalog
  observations, not a transfer of the September approval to the new digest.
- Compared the [official Go SDK](https://github.com/scaleway/scaleway-sdk-go/tree/5b23725addde5feee4fea5c961c1191f08f79402/api)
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
  independently prove a supported, directly callable customer API. The
  original investigation could not establish a direct HTTP commitment
  for 15 candidates. That question is distinct from SDK scope.

## Unlisted Schemas

All 76 operations declare the `scaleway` API-key security scheme
(`X-Auth-Token`), including operations whose descriptions say otherwise.
That generated annotation is not proof of actual authentication behavior.
Only the next-hop route list and the control-panel list have matching
method/path pairs in the pinned generated Go files.

### 1. VPC v2: Private Network With NICs

**Unlisted-only, 2 reads.** The [schema](https://www.scaleway.com/en/developers/api/vpc/private-network-with-nics/v2/schema.yml)
defines `ListPrivateNetworksWithNics` and `GetPrivateNetworkWithNics`.
The [listed VPC v2 API](https://www.scaleway.com/en/developers/api/vpc/v2/schema.yml) has ordinary Private Network
reads. The [Instance v1 API](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml) has server-scoped
private NIC reads. Neither describes the expanded, regional network-with-NICs
view. Do not infer equivalence by joining other APIs.

### 2. VPC v2: Routes With Next Hop

**Experimental, 1 read.** The
[schema](https://www.scaleway.com/en/developers/api/vpc/routes-with-nexthop/v2/schema.yml) defines
`ListRoutesWithNexthop`. The [documented CLI](https://www.scaleway.com/en/developers/cli/vpc) exposes `scw vpc route list`
with next-hop filters. Its [implementation](https://github.com/scaleway/scaleway-cli/blob/2aa90573dab3eab0794f8ade84a37b69f83857fe/internal/namespaces/vpc/v2/vpc_cli.go#L1893)
and the [Terraform routes data source](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/internal/services/vpc/routes_data_source.go#L160)
both use the [exact Go operation](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/vpc/v2/vpc_sdk.go#L3053).
The listed VPC route CRUD methods do not include an equivalent list.
The tooling evidence does not establish a separate direct HTTP guarantee.
Do not invent a list on the regular routes collection.

### 3. Managed PostgreSQL/MySQL v1: Encryption

**Unlisted-only, 1 sensitive read.** The [RDB schema](https://www.scaleway.com/en/developers/api/managed-database-postgre-mysql/encryption/v1/schema.yml)
has `GetEncryptionKey` and a string field named `encryption_key`. It does
not establish whether this is key material or another representation.
The [official encryption-at-rest guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/managed-databases-for-postgresql-and-mysql/api-cli/setting-up-encryption-at-rest.mdx#L12)
documents enabling encryption on creation or upgrade, not reading that field.
[Key Manager v1alpha1](https://www.scaleway.com/en/developers/api/key-manager/v1alpha1/schema.yml) is a separate
service. This read is [not exposed by the RDB client](SCALEWAY_RDB.md);
do not treat the field as ordinary metadata.

### 4. Domains v2beta1: Suggestions

**Unlisted-only, 1 read.** [ListSuggestions](https://www.scaleway.com/en/developers/api/domains-and-dns/suggestion/v2beta1/schema.yml)
proposes similar names. The [registration guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/domains-and-dns/how-to/register-internal-domain.mdx)
and [Registrar API](https://www.scaleway.com/en/developers/api/domains-and-dns/registrar/v2beta1/schema.yml)
cover availability checking, including `SearchAvailableDomains`. Checking
whether a name is available does not establish support for generating
alternatives. The excluded SDK console search is not this endpoint.

### 5. Web Hosting v1: Control Panel

**Experimental, 1 read.** The
[CLI reference](https://www.scaleway.com/en/developers/cli/webhosting)
documents `scw webhosting control-panel list`. Its
[implementation](https://github.com/scaleway/scaleway-cli/blob/2aa90573dab3eab0794f8ade84a37b69f83857fe/internal/namespaces/webhosting/v1/webhosting_cli.go#L550) calls the
[Go operation](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/webhosting/v1/webhosting_sdk.go#L3516) matching the
[unlisted list schema](https://www.scaleway.com/en/developers/api/webhosting/control-panel/v1/schema.yml).
The similarly named [SDK change 2808](https://github.com/scaleway/scaleway-sdk-go/pull/2808/files)
added a field to the **public offer** object, not public status for the
standalone list. Its experimental admission is independent of
[ListOffers](https://www.scaleway.com/en/developers/api/webhosting/offer/v1/schema.yml).

### 6. Web Hosting v1: Dedibox

**Unlisted-only, 1 migration.** The [schema](https://www.scaleway.com/en/developers/api/webhosting/dedibox/v1/schema.yml)
describes `MigrateDediboxHosting`. The [migration guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/webhosting/how-to/migrate-webhosting-plan.mdx)
offers the Dedibox console and a Scaleway migration form. The listed
[Hosting API](https://www.scaleway.com/en/developers/api/webhosting/hosting/v1/schema.yml) has
`MigrateControlPanel`, not this cross-account migration. The supported
interactive migration does not establish a customer automation contract.

### 7. IAM v1alpha1: Unauthenticated

**Unlisted-only, 14 operations.** The [schema](https://www.scaleway.com/en/developers/api/iam/unauthenticated/v1alpha1/schema.yml)
describes access without authentication yet declares the API-key scheme
above. The [federation guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/iam/user-provisioning/set-up-identity-federation.mdx)
describes interactive SSO. The [IAM FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/iam/faq.mdx#L17) points
automation to applications and API keys. The [listed IAM API](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml)
covers configuring sign-in methods, SAML and SCIM. This does not publish the
login, MFA or session lifecycle as client APIs. The separate experimental
[ParseSamlMetadata](SCALEWAY_IAM_SECURITY.md) contract does not enable these
flows or grant permission to automate console login.

### 8. Account v3: ISO Code

**Unlisted-only, 2 reads.** The [schema](https://www.scaleway.com/en/developers/api/account/iso-code/v3/schema.yml)
lists countries and subdivisions. The [billing details guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/billing/billing-management/change-billing-information.mdx#L23)
describes country-specific forms. Neither the underlying ISO codes nor the
need for a country selector establishes a public Account lookup API.

### 9. Account v3: Organization

**Unlisted-only, 11 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/organization/v3/schema.yml)
mixes general information, support plans, billing, onboarding and lifecycle
changes. [IAM permission sets](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
distinguish organization read and management access; the
[support plan guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/support/configure-support-plans.mdx)
documents the console. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L30)
names 6 of the 11 operations as logged. That is event coverage, not an API
client contract. Neither reads nor changes are admitted. Do not substitute
IAM or partner-scoped `GetOrganization` for Account v3.

### 10. Account v3: Unauthenticated

**Unlisted-only, 1 operation.** The [schema](https://www.scaleway.com/en/developers/api/account/unauthenticated/v3/schema.yml)
defines `ComputePasswordStrength`. The [password guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/change-password.mdx)
describes changing a password in account settings, not a service for
applications to assess passwords remotely. No direct-use or privacy terms for
this operation were established. Do not submit a password for discovery.

### 11. Account v3: Unauthenticated User

**Unlisted-only, 19 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/unauthenticated-user/v3/schema.yml)
covers account signup, login, recovery, validation and related ceremonies.
[Signup](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/setup-lifecycle/create-an-account.mdx) and
[recovery](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/recover-a-lost-password.mdx)
are documented user journeys. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L39)
names 12 of these operations. Neither logging nor user-facing support
establishes third-party automation or resolves the security contradiction.
The [train boundaries](scaleway-commit-plan.md#outside-the-provider-api-claim)
exclude console automation absent an explicit programmatic contract.

### 12. Account v3: User

**Unlisted-only, 22 operations.** The [schema](https://www.scaleway.com/en/developers/api/account/user/v3/schema.yml)
mixes profile, preferences, memberships and subscriptions with credentials,
MFA and phone verification. [Audit Trail](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/audit-trail/reference-content/adt-supported-endpoints.mdx#L16)
names 14 of these operations. The [MFA guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/account/login-credentials/use-2fa.mdx)
covers the console. The public IAM v1alpha1 user-management operations have
different paths and principals. The exclusion of these Account routes
does not exclude the listed IAM operations.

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

The [pinned code](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/artifactregistry/v1alpha1/artifactregistry_sdk.go#L925)
contains 18 regional requests under `/artifact-registry/v1alpha1`: 5 registry,
5 namespace, 3 repository and 5 artifact/tag operations. This is a genuine
catalog omission, not an alias for Container Registry v1. The
[experimental supplement](SCALEWAY_SDK_SUPPLEMENT.md#c3-and-c28)
preserves the access restriction. Do not assume the separate OCI
distribution adapter covers it.

### 14. Billing v2

**Experimental, 16 global requests.** Keep the two groups distinct.

- **11 budget, alert and notification operations.** The [Go change 3134](https://github.com/scaleway/scaleway-sdk-go/pull/3134)
  adds v2 billing alerts. The [CLI reference](https://www.scaleway.com/en/developers/cli/billing),
  [Terraform budget resource](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/docs/resources/billing_budget.md),
  [BillingManager permission](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
  and [alert guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/billing/finops/use-billing-alerts.mdx) support customer
  budget management. The [Go client](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/billing/v2/billing_sdk.go#L454)
  uses `/billing/v2`. This is strong evidence for the capability, not a
  published direct HTTP specification for all 11 methods.
- **5 electronic-address operations.** [Change 3266](https://github.com/scaleway/scaleway-sdk-go/pull/3266)
  and the [pinned electronic billing client](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/billing/v2/billing_sdk.go#L719)
  establish a distinct `electronic-address` collection. Do not extend
  permissions or support claims for alerts to these operations.

Neither [Billing v2beta1](https://www.scaleway.com/en/developers/api/billing/v2beta1/schema.yml) nor
[FinOps v2beta1](https://www.scaleway.com/en/developers/api/billing_finops/v2beta1/schema.yml) contains these
collections. Neither replaces the other. The [SDK review](SCALEWAY_SDK_EXPERIMENTAL.md)
provides separate contracts for both groups, not a public v2 schema.

### 15. DataViz v1alpha1

**Experimental, 19 regional requests.**
[Go SDK v1.40.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.40.0)
(2026-11-23) introduces managed Grafana deployments and a provisioning
example; [v1.41.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.41.0)
(2026-11-30) adds certificate deletion. [CLI v2.66.0](https://github.com/scaleway/scaleway-cli/releases/tag/v2.66.0)
also enables DataViz. The [pinned client](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/dataviz/v1alpha1/dataviz_sdk.go#L1027)
has 19 regional requests for deployments, versions, node types, endpoints,
users and certificates. This is not just access to a Cockpit dashboard.
Keep this SDK projection separate from the 42 listed Cockpit v1 control
operations (11 global and 31 regional) at C64. Eligibility for one
does not establish eligibility for the other.

### 16. Resource v1

**Shared model, not an omitted service at this revision.** The entire
[generated file](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/resource/v1/resource_sdk.go#L41) defines
`ResourceType`, its values and conversion helpers. No request path, service
client or HTTP method is defined. The [Audit Trail import](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/audit_trail/v1alpha1/audit_trail_sdk.go#L17)
and [typed resource field](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/audit_trail/v1alpha1/audit_trail_sdk.go#L1784)
identify the consumer. Associate enum review with Audit Trail v1alpha1.
[Search v1alpha1](https://www.scaleway.com/en/developers/api/search/v1alpha1/schema.yml) is the separately
cataloged resource search interface. This is evidence about the package,
not proof that no resource service can exist in the future.

### 17. VPS v1

**Experimental, 12 global requests.**
[Go SDK v1.40.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.40.0)
introduces VPS management and shows server listing. The
[pinned client](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/vps/v1/vps_sdk.go#L505) contains 12 global requests under
`/vps/v1` for servers, lifecycle, offers, OS and locations.
The [Dedibox VPS FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/dedibox-vps/faq.mdx#L112) documents management
through the Dedibox console. A commercial VPS product and an SDK example
do not establish the same account entitlement, wire contract or replacement
for Dedibox v1. Confirm VPS eligibility separately from both Instances and
Dedibox dedicated servers.

## 18. September Reseller v1

**Superseded; not a conclusion based on disappearance.** The 2026-09-26
[archived schema](../provider-drift/scaleway/sdk/sources/a506856983c5b86e29353faececaa78fa0081e43b3f3b4f7cbd516d406abbf07.gz)
(build `v1.8872.0`) explicitly deprecates the API and names Partner as its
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

| Family and source | Count | Reviewed disposition |
| --- | ---: | --- |
| [Load Balancer v1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/lb/v1/lb_sdk.go#L7128) | 54 | 53 regional methods are superseded: the [2023-05-22 notice](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/changelog/may2023/2023-05-22-load-balancers-deprecated-regional-api-is-deprecated.mdx) directs clients to the zoned API. The separate [zoned IPAM transfer](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/lb/v1/lb_sdk.go#L5403) is experimental (C36), not a regional fallback. |
| [Dedibox v1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/dedibox/v1/dedibox_sdk.go#L7787) | 53 | Experimental (C39-40): 38 RPN, RPN-SAN and RPN-group requests, 8 IPv6, 6 invoice/refund and 1 order-eligibility check. Check linked-account eligibility; the [listed server API](https://www.scaleway.com/en/developers/api/dedibox/v1/schema.yml) does not cover these groups. |
| [Edge Services v1beta1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/edge_services/v1beta1/edge_services_sdk.go#L3269) | 12 | Experimental (C34): stage lookups, VPC endpoints and validation helpers. |
| [IAM v1alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/iam/v1alpha1/iam_sdk.go#L4721) | 7 | Experimental SAML parsing (C16); exclude JWT issuance and five WebAuthn methods. These seven are distinct from the 14 unlisted IAM operations. |
| [Instance v1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v1/instance_sdk.go#L4708) and [v2alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/instance/v2alpha1/instance_sdk.go#L4874) | 3 + 1 | Unexported server setter and two block migration requests ([documentation hidden](https://github.com/scaleway/scaleway-sdk-go/pull/2058)); separately, Spot start is explicitly documented in [CLI v2.69.0](https://github.com/scaleway/scaleway-cli/releases/tag/v2.69.0). Exclude the setter; migration (C19) and Spot start (C20) are experimental. |
| [Jobs v1alpha1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/jobs/v1alpha1/jobs_sdk.go#L1191) and [v1alpha2](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/jobs/v1alpha2/jobs_sdk.go#L1732) | 2 + 2 | Exclude resource and limit discovery in both versions: console-only methods. |
| [Secret Manager v1beta1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/secret/v1beta1/secret_sdk.go#L1315) | 3 | Experimental browse, tag and type listings; distinct from ordinary secret listing. |
| [Domain v2beta1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/domain/v2beta1/domain_sdk.go#L5773) | 2 | Exclude `GetServiceInfo` and `SearchAvailableDomainsConsole`. Neither is the listed registrar search or the unlisted suggestions path. |
| [Kubernetes v1](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/k8s/v1/k8s_sdk.go#L3488) | 2 | Exclude both node-installer methods: metadata and external-node authentication. |
| [Autoscaling v1alpha2](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/autoscaling/v1alpha2/autoscaling_sdk.go#L1215) | 1 | `ListLogs` is experimental (C20) and deprecated in Go. Deprecation alone does not establish removal. |
| [VPC v2](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/vpc/v2/vpc_sdk.go#L2219) | 1 | Experimental legacy custom route propagation (C31). [Terraform's VPC reference](https://github.com/scaleway/terraform-provider-scaleway/blob/0bbe1e9edb3cb91b2d9c9658cc2303619b38fecb/docs/resources/vpc.md#L29) deprecates the setting for new VPCs. The [routing guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/vpc/reference-content/understanding-routing.mdx#L77) distinguishes VPCs already using routing before 2025-07-01. |

Of the 143, exclude 53 regional methods. The [route review](../provider-drift/scaleway/experimental/review.md)
admits 75 of the remaining 90 as experimental and excludes 15. The other
47 admissions in that review are Billing v2, DataViz and VPS. The two
unlisted reads already matched the catalog and are not part of the 208.

An example of why cross-checking is necessary: the [Audit Trail list](https://www.scaleway.com/en/docs/audit-trail/reference-content/adt-supported-endpoints/)
still includes Public Gateway v1, while the [product FAQ](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/public-gateways/faq.mdx#L29)
specifically dates its removal to 2025-11-03 and
[Go v1.43.0](https://github.com/scaleway/scaleway-sdk-go/releases/tag/v1.43.0)
records the move to v2.

## Additional HTTP Surfaces

**Scope decision, 2026-12-28.** The maintainer approved the reviewed remote
SDK interfaces for `1.2.0`. Track [IdP-managed provisioning](#iam-scim-provisioning)
and [in-VM metadata](#instance-local-metadata-api) as two separate future
integrations. Both are documented for specific callers. Neither is classified
as private, removed or unsupported by Scaleway. Neither has a binding, route
or execution owner in the [protocol inventory](SCALEWAY_PROTOCOL_INVENTORY.md).
The [ledger](SCALEWAY_COVERAGE.md) counts 1,591 control and 171 data-plane
contracts, including the related remote management operations but no
guest-local requests or identity-provider provisioning requests. Each
integration needs a separate scope and transport review before implementation.

### IAM SCIM provisioning

**Disposition: documented identity-provider integration; no provisioning
client.** The [Scaleway guide](https://www.scaleway.com/en/docs/iam/user-provisioning/manage-users-with-scim/)
(page reviewed 2026-02-05) describes changes initiated by the identity
provider (IdP) in a configured Organization. The IdP receives its own
base URL and SCIM token. Ten documented capabilities do **not** imply ten
distinct HTTP operations:

| Subject | Documented capabilities | Boundary |
| --- | --- | --- |
| Users | Create, update, lock, unlock, delete | Matching uses usernames by default. Locking is not necessarily a separate route. |
| Groups | Create, update, delete | No nested groups. |
| Memberships | Add or remove users | No separate membership endpoint inferred. |

The [pinned IAM v1alpha1 schema](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml)
(SHA-256 `6d680cf8cccad34dd869519db0855ce4c8ac5e993771b1132285522fb75f28d6`,
lines 208-213, 473-484, 1771-1825, 3621-3670 and 4713-4864) and
[Go management client](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/iam/v1alpha1/iam_sdk.go#L5227)
support a different set of seven operations, already in [C16](SCALEWAY_IAM_SECURITY.md):
`GetOrganizationScim`, `EnableOrganizationScim`, `DeleteScim`,
`ListScimTokens`, `GetScimToken`, `CreateScimToken` and `DeleteScimToken`.
The declared enable response is a `Scim` configuration.
`CreateScimTokenResponse` declares `token` metadata and `bearer_token`;
neither the configuration nor the token models specify a provisioning
origin. Do not infer a combined API operation from the console workflow.

**If admitted:** first pin a provider-specific client profile and supported
version. Map each capability above to confirmed paths, verbs, identifiers,
attributes, update semantics, success and error bodies. Resolve whether
lookup, filtering, pagination, discovery and bulk requests are supported.
[RFC 7643](https://www.rfc-editor.org/rfc/rfc7643) and
[RFC 7644](https://www.rfc-editor.org/rfc/rfc7644) describe standards, not
Scaleway's complete implementation or eligibility for a standalone SDK.
Require explicit Organization and provisioning endpoint binding, separate
authorization, and tests for partial changes and delayed synchronization.
Do not derive an endpoint from an IAM ID or add a general IdP sync engine.

### Instance-local Metadata API

**Disposition: documented in-guest HTTP interface; no guest client.**
The [Instance v1 schema](https://www.scaleway.com/en/developers/api/instance/v1/schema.yml)
(SHA-256 `c4b9c551f20f3f800efc12f131f9ea72e938bc864a6e338077649509a838133a`,
lines 172-184) distinguishes [guest and remote access](https://www.scaleway.com/en/developers/api/instance/user-data).
The [cloud-init guide](https://www.scaleway.com/en/docs/instances/how-to/use-cloud-init/)
places metadata access inside a running Instance. The
[five handwritten Go operations](SCALEWAY_SDK_SUPPLEMENT.md#guest-local-instance-metadata)
are evidence of a separate client surface, not additional methods on the
zonal server endpoint.

The existing [remote Instance v1 client](SCALEWAY_COMPUTE.md) addresses an
explicit zone and server ID. `ListServerUserData` and `GetServerUserData`
belong to C18; `SetServerUserData` and `DeleteServerUserData` to C19.
The [Go comparison](../provider-drift/scaleway/sdk/routes.json) matches
list and delete. Get and set are catalog-only **in that comparison**.
All four have remote contracts. Remote writes declare 204; the guest
helper expects 200. Neither the separate v2alpha1 contracts nor the guest
operations are fallbacks for these calls.

**If admitted:** inventory the five relative requests separately: read
configuration, list keys, read bytes, replace bytes and delete a key.
Review the IPv4/IPv6 guest-only destination rules, the provider's source
port requirement for user data, exact key encoding, status codes, field
shapes, formats and size limits. Use an opt-in guest transport, bounded
responses, explicit write decisions and synthetic three-mode fixtures.
Do not introduce implicit discovery, remote API credential fallback,
automatic mutation retries or execution of user data.

The [offline supplement](../scripts/scaleway_supplement_evidence.py)
checks the pinned guest code and 11 related control operations. It does
not verify mutable guides or grant access to either surface.

### Counterexample: PostgREST

The [Serverless SQL guide](https://github.com/scaleway/docs-content/blob/b5c6a0d6b28a29e6566eed11a6d0ac1f0e9e4f05/pages/serverless-sql-databases/api-cli/postgrest-row-level-security.mdx#L60)
directs the user to install PostgREST. That example is not evidence for a
Scaleway-operated REST query endpoint.
