# cloud-sdk-scaleway

Scaleway provider for [cloud-sdk](https://github.com/valkyoth/cloud-sdk).
This branch is under development. The crate is not published. Source
inventories describe provider contracts, not completed SDK coverage.

> **Costs:** A Scaleway request can create charges, change access or delete
> data. Check the account, product, region, resource, cost and operation
> before authorizing a request. Access keys do not provide a spending limit.

## Service identities

```rust
use cloud_sdk::{ProviderMarker, ServiceMarker};
use cloud_sdk_scaleway::{
    Scaleway, identity::{ApiVersion, ReleaseTrack}, service::{Control, Generative},
};

assert_eq!(Scaleway::ID.as_str(), "scaleway");
assert_ne!(Control::ID, Generative::ID);
assert_eq!(ApiVersion::V1Alpha2.track(), ReleaseTrack::Alpha);
assert!(ApiVersion::parse("latest").is_err());
```

An API's wire version is not its SDK version. For example, an alpha version
does not acquire a stable API guarantee by shipping in a stable crate. Select
a documented version explicitly. Control, S3, SQS, SNS, registry distribution,
Cockpit and Generative APIs have separate service identities.

Use the [endpoint policy](https://github.com/valkyoth/cloud-sdk/blob/scaleway/docs/SCALEWAY_ENDPOINTS.md)
to bind a location, resource and project to a destination. A URL returned
by an API is metadata, not permission to send a credential there.

With `alloc`, [credentials](https://github.com/valkyoth/cloud-sdk/blob/scaleway/docs/SCALEWAY_CREDENTIALS.md)
support ingestion from mutable storage, account and origin bindings,
explicit rotation and revocation. Select the credential family required by
the operation. Rotating a local credential does not revoke a remote key.

## Features

The default build uses `no_std` and has no allocator, runtime or network
client requirement. `alloc` enables allocation-backed SDK facilities. `serde`
adds exact wire-version serialization; `std` enables standard-library
support without selecting a network client.

[Project roadmap](https://github.com/valkyoth/cloud-sdk/blob/scaleway/docs/scaleway-commit-plan.md)
and [coverage policy](https://github.com/valkyoth/cloud-sdk/blob/scaleway/docs/SCALEWAY_COVERAGE.md).
