# Scaleway Block Storage

Use `control::block::{v1,v1alpha1}::api` (select one version) with
the [control feature](SCALEWAY_CONTROL.md). Both tracks provide volume
types, volume and snapshot CRUD, import and export. The legacy S3 import
belongs to `v1alpha1` only. Never fall back to another track on an error.

## Prepare a volume

```rust
use cloud_sdk_scaleway::{
    control::{block::v1::api::*, Intent, StorageChange, StorageReview},
    identity::{Locality, ProjectId, Zone},
};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let project = ProjectId::new("22222222-2222-4222-8222-222222222222")?;
let zone = Locality::Zonal(Zone::FrPar1);
let size = 1_000_000_000;
let source = CreateVolumeRequestFromEmpty::object(size)?;
let request = CreateVolume::request("archive", project.as_str())?
    .with(CreateVolume::PERF_IOPS, 5000)?
    .with(CreateVolume::FROM_EMPTY, &source)?;
let review = StorageReview::new::<CreateVolume>(project, zone, StorageChange::Empty(size))?;
let intent = Intent::default().storage(&review);
# let _ = (request, intent);
# Ok(()) }
```

No HTTP request is made above. Pass the request and intent to the
[review and authorization flow](SCALEWAY_CONTROL_EXECUTION.md).
Authorize only after checking the actual cost, locality, KMS access and
availability of the performance class. Inspect the complete prepared
request, including fields outside the typed storage review.

- `ListVolumeTypes` is public product metadata. The v1alpha1 row does
  not declare a zone, so an absent echo relies on the requested route.
  Any supplied zone must match exactly. The v1 catalog requires the echo.
- List operations on volumes and snapshots require an explicit project:
  these objects do not echo an organization. Match returned project, zone,
  resource ID, optional SRN and applicable parent or reference IDs.
- The [Block API](https://www.scaleway.com/en/developers/api/block/)
  contract used for creates and resizes is 1 GB through 10 TB in decimal
  GB steps. A larger observed volume is not rejected solely for exceeding
  that write limit. An existing volume can grow or keep its size, not shrink.
- For a restore, check source access, location and observed snapshot size.
  Use `StorageChange::Restore`. Visibility changes require the matching
  `visibility` decision even for explicit `false`. A public snapshot can
  expose all of its contents.
- [Snapshot transfers](https://www.scaleway.com/en/docs/instances/how-to/snapshot-import-export-feature/)
  require the exact regional bucket and object key. Independently check
  permissions, image format and overwrite risk. If supplied, the import
  size must be 1 GB through 1 TB. These are control-plane actions; the SDK
  does not open returned links or upload a local file.
- Pass a zero attachment/reference count to `StorageChange::Delete` only
  after checking all references, detach transitions and applicable locks.
  This is caller evidence, not an atomic server guard. The service may
  change state before the request arrives.

Use `StorageState::classify` on the returned status and the bounded
[workflow policy](SCALEWAY_WORKFLOWS.md) for subsequent observations.
An accepted request, missing resource, locked state or unknown status does
not prove completion. Reconcile uncertain delivery before another mutation.
