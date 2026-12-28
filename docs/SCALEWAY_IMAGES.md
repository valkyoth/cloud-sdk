# Scaleway Registry Control

Enable `control`. The [typed control interface](SCALEWAY_CONTROL.md) binds
the standard protected token to `api.scaleway.com`. No image, blob, OCI
distribution challenge, manifest or upload is handled here. Do not copy
credentials to a returned hostname or interpret a response field as a URL
to follow. There is no third-party SDK runtime.

| Module under `cloud_sdk_scaleway::control` | Source and scope |
| --- | --- |
| `registry::v1::api` | 12 [Container Registry v1](https://www.scaleway.com/en/developers/api/registry/v1/schema.yml) operations under `/registry/v1/regions/{region}`. The locked path enum admits Paris, Amsterdam, Warsaw and Milan. |
| `artifactregistry::v1alpha1::api` | 18 [experimental customer SDK contracts](SCALEWAY_SDK_SUPPLEMENT.md#wire-contract) under `/artifact-registry/v1alpha1/regions/it-mil`. Physical Artifact Registry is **Milan only** and requires enrollment. |
| `images` | Independently supplied parent identities, quota and action evidence for either product. |

## Selection

Use fresh, independently verified IDs. Keep the `RegistryBinding` alive
until the attempt completes. The account must exactly match the client,
including any selected organization. Send the actual project filter for
project inventories; the organization filter cannot broaden a project.
An organization-only scope is permitted for Container namespace list/create
(the create selector is deprecated), scoped image inventories and physical registry lists. These
operations need exactly one owner. Use project scope for everything else.

| `RegistryTarget` | Allowed operations |
| --- | --- |
| `Containers` | ListNamespaces, CreateNamespace (Container) |
| `Namespace` | GetNamespace, UpdateNamespace, DeleteNamespace, ListImages by namespace |
| `ImageInventory` | ListImages by project or organization; every returned parent must be in the reviewed set |
| `Image` | GetImage, UpdateImage, DeleteImage, ListTags |
| `Tag` | GetTag, DeleteTag by tag UUID |
| `PhysicalRegistries` | ListRegistries, CreateRegistry |
| `PhysicalRegistry` | GetRegistry, UpdateRegistry, DeleteRegistry, ListNamespaces, CreateNamespace (Artifact) |
| `ArtifactNamespace` | GetNamespace, UpdateNamespace, DeleteNamespace, ListRepositories |
| `Repository` | GetRepository, DeleteRepository, ListArtifacts, DeleteArtifacts |
| `Artifact` | GetArtifact, CreateArtifactTag, DeleteArtifactTags by tag name |

The API often sends only a leaf ID. For example, `GetTag` sends neither
image nor namespace, and its normal reply echoes only the image. A physical
artifact normally echoes its repository, not the repository's parents.
Verify the entire chain and account membership independently first. The SDK
checks IDs on the wire and all available parent echoes, not remote ownership
or continued freshness. Never use an SRN as proof of project membership.

```rust
use cloud_sdk_scaleway::control::{
    Intent, images::{RegistryBinding, RegistryChange, RegistryReview, RegistryTarget,
        RegistryVisibility}, registry::v1::api::UpdateImage,
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region, ResourceId};

let image = ResourceId::new("44444444-4444-4444-8444-444444444444")?;
let binding = RegistryBinding {
    account: AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?),
    region: Region::FrPar,
    target: RegistryTarget::Image {
        namespace: ResourceId::new("33333333-3333-4333-8333-333333333333")?,
        image,
    },
};
let request = UpdateImage::request(image.as_str(), "private")?;
let review = RegistryReview::container(&binding)
    .change(RegistryChange::Visibility(RegistryVisibility::Private));
let intent = Intent::default().registry(review);
# let _ = (request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

An eligible Artifact Registry customer must also opt into experimental
behavior. The constructor below does not check the customer's enrollment
with Scaleway; it records an independent confirmation.

```rust
use cloud_sdk_scaleway::control::{
    Intent, Operation, artifactregistry::v1alpha1::api::ListArtifacts,
    images::{RegistryBinding, RegistryReview, RegistryTarget},
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, ProjectId, Region, ResourceId};

let repository = ResourceId::new("77777777-7777-4777-8777-777777777777")?;
let binding = RegistryBinding {
    account: AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?),
    region: Region::ItMil,
    target: RegistryTarget::Repository {
        registry: ResourceId::new("66666666-6666-4666-8666-666666666666")?,
        namespace: ResourceId::new("33333333-3333-4333-8333-333333333333")?,
        repository,
    },
};
let request = ListArtifacts::request(repository.as_str())?
    .with(ListArtifacts::PAGE, 1)?
    .with(ListArtifacts::PAGE_SIZE, 20)?
    .with(ListArtifacts::TAGS_FILTER, "untagged_only")?;
let intent = Intent::default().experimental()
    .registry(RegistryReview::eligible_artifacts(&binding));
assert!(ListArtifacts::route(Locality::Regional(Region::FrPar)).is_err());
# let _ = (request, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

## Changes and execution

A review starts at `Observe`. `Intent::registry` replaces the previous
product approval. For reads use `read_blocking`, `read_async` or
`read_local_async`. For writes use `client.prepare(&request, intent)`,
inspect the exact method, target and bytes privately, then
[review, authorize and dispatch once](SCALEWAY_CONTROL_EXECUTION.md).
Each change requires a satisfied precondition from a fresh observation
and the separate matching decision, cost where applicable, context and
permit validity. Recheck before authorization if remote state may have
changed. This is not a conditional write or a remote lock.

| `RegistryChange` | Required review |
| --- | --- |
| `CreateNamespace` | Container name, public flag and capacity; billable mutation. Omitted `is_public` only admits a private result. The v1 quickstart cautions one per region, so the client requires `used == 0`. |
| `Provision` | Physical registry or namespace name, optional exact KMS ID and capacity; billable mutation. |
| `CreateTag` | Artifact tag name and capacity; mutation. Check for an existing tag binding first. |
| `Description` | Description only; no empty PATCH. Container PATCH supports explicit JSON null. |
| `Visibility` | Namespace public/private or explicit nullable reset; image public/private/inherit. Review possible exposure of existing images and inherited access before changes. Unknown visibility cannot be requested. |
| `SetKey` | Physical registry default key or namespace key. Independently check key ownership, region, permissions and state. Omission, an explicit empty string and a key UUID are different. No input null. |
| `DeleteTree` | Destructive approval of the selected namespace, image, physical registry or repository, including effects on contents. |
| `DeleteTag` | Destructive approval for one Container tag UUID and exact required `force` boolean, even though the query field is deprecated. Check all tags sharing its digest. |
| `DeleteArtifactTags`, `DeleteArtifacts` | Destructive approval of the exact ordered names or artifact UUIDs. No empty, duplicate or reordered selectors. Check every ID against the selected repository first; the batch request sends only repeated `artifact_ids`. |

Description may accompany a visibility or key change. Review those bytes
too. `RegistryQuota` is a caller-selected count ceiling: one additional
object must fit without overflow. It does not reserve capacity. Neither
locked API supplies a dedicated quota, garbage collection or lifecycle
operation. No such action is simulated with a batch delete.

## Responses and bounds

- The [ledger](SCALEWAY_COVERAGE.md) specifies JSON HTTP 200 for Container
  operations. The Artifact projection establishes 2xx, not individual
  statuses. The shared policy admits JSON 200/201 for its resource and
  page replies; `DeleteArtifacts` instead requires empty 200/204.
  HTTP 202 is pending and requires reconciliation, not a completed change.
- Each returned resource must have a canonical non-nil UUID, name, exact
  region and immediate parent where applicable. Container namespaces and
  physical registries must include the organization and project. A supplied
  SRN must pass the [reviewed parser](SCALEWAY_ENDPOINTS.md) and agree on
  service, region, type and ID. The experimental projection documents
  only a string, so unrecognized Artifact SRNs fail closed.
- The client limits descriptions to 4096 bytes, names to 255 bytes,
  returned artifact paths to 1024 bytes and tags to 128 ASCII bytes.
  Container namespaces use lowercase letters, digits and internal
  `_`, `-` or `.`. Image paths additionally check each separator and
  component. Tags permit ASCII letters, digits, `_`, `.` and `-` but no
  leading dot or dash. Physical registry, namespace and repository names
  use a single unreserved segment. Digests are syntax checks, not content
  verification. Endpoint fields never change the request authority.
- Scoped image inventory and delete lists are limited to 100 selections;
  per-resource tag arrays to 256 unique tags. These are local guards,
  subject to tighter global wire and body bounds. Do not silently truncate.
- Page numbers start at one; page sizes are 1 through 100. Validate the
  body total and all returned rows, including exact Container name filters,
  partial Artifact name filters and tagged/untagged selections. Use
  [page evidence](SCALEWAY_PAGINATION.md) with the original scope. No
  automatic iteration, polling, redirects or retries.
- Treat returned data, paths, request fields, digests and key identifiers as
  private. No row issues a token. Do not log protected observations or
  authorize further operations from unknown status values. After cancellation,
  malformed success, partial completion or uncertain delivery, reconcile
  the actual effect on each resource before preparing any new operation.
  Never replay an entire batch to recover from a partial result.
