# Scaleway File Storage

Use the regional [File Storage API](https://www.scaleway.com/en/developers/api/file-storage/v1alpha1/schema.yml)
under `control::file::v1alpha1::api`. The pinned service covers filesystems,
filesystem types, snapshots and attachment listing. It exposes no export,
mount or permission-changing endpoint. These are control operations, not
an NFS or SMB client.

## Restore a snapshot

```rust
use cloud_sdk_scaleway::{
    control::{file::v1alpha1::api::*, Intent, StorageChange, StorageReview},
    identity::{Locality, ProjectId, Region, ResourceId},
};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let project = ProjectId::new("22222222-2222-4222-8222-222222222222")?;
let snapshot = ResourceId::new("44444444-4444-4444-8444-444444444444")?;
let from = CreateFileSystemRequestFromSnapshot::object(snapshot.as_str())?;
let request = CreateFileSystem::request("restore", project.as_str())?
    .with(CreateFileSystem::FROM_SNAPSHOT, &from)?;
let review = StorageReview::new::<CreateFileSystem>(
    project,
    Locality::Regional(Region::FrPar),
    StorageChange::Restore { snapshot, original: 25_000_000_000, resize: None },
)?;
let intent = Intent::default().storage(&review);
# let _ = (request, intent);
# Ok(()) }
```

Use the independently observed size of an available snapshot in the intended
region and project, not the sample value. A null snapshot size is unknown,
not zero. The service does not echo the original snapshot ID on a restored
filesystem. Verify ownership and returned state separately. The example
only constructs the input; use [checked execution](SCALEWAY_CONTROL_EXECUTION.md)
to review exact bytes and cost before dispatch.

- Creation takes a snapshot or `from_empty.size`, never both. The older
  top-level size is accepted alone. Requests use decimal GB steps from
  25 GB to 50 TB. A resize must grow the filesystem.
- Project-scoped listings require the project selector. Organization-wide
  results require an organization selector and matching organization in
  every result. Attachments have no account echo. Use an independently
  checked filesystem or resource ID. The SDK binds any requested zone to
  the region and checks returned references and filters.
- Recheck permissions, all attachment pages, active mounts, snapshot
  dependencies and locks before deletion. A reviewed zero count is a
  precondition, not a server lock. A lost response requires reconciliation,
  not a blind retry. A filesystem deletion returns no body; a snapshot
  deletion returns its status. See [storage reviews](SCALEWAY_BLOCK.md)
  for state and approval behavior.
