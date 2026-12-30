# cloud-sdk-scaleway

The Scaleway provider for [cloud-sdk](https://crates.io/crates/cloud-sdk)
supports control APIs, Object Storage, messaging, registries, observability
and AI. The default build is `no_std` and makes no network requests.

This crate is not yet published. Check the [service index](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_SERVICES.md)
for API versions, experimental operations and protocol limits. Coverage
counts refer to offline fixtures, not live access to every service.

[Install](#install) | [List projects](#list-projects) |
[Read Edge Services nodes](#read-edge-services-nodes) | [Features](#features)

## Try Offline

Run the [list_projects example](https://github.com/valkyoth/cloud-sdk/blob/main/crates/cloud-sdk-scaleway/examples/list_projects.rs) from the repository root.
It uses a local fixture, not a live account:

```sh
cargo run --locked -p cloud-sdk-scaleway --features control --example list_projects
```

The mock verifies the request path and headers. The real client below uses
the same typed `ListProjects` request and response.

## Install

The SDK pins direct third-party dependencies to exact versions. For fixes
outside those pins, update the SDK checkout and verify your lockfile;
`cargo update` alone cannot override an exact requirement.

From a checkout of the repository, replace `/path/to/cloud-sdk`
with its absolute path. The identity example imports the core traits
directly, so it needs both dependencies:

```sh
cargo add cloud-sdk-scaleway --path /path/to/cloud-sdk/crates/cloud-sdk-scaleway --features control,blocking-rustls
cargo add cloud-sdk --path /path/to/cloud-sdk/crates/cloud-sdk --no-default-features
```

After publication, install the same features from crates.io instead:

```sh
cargo add cloud-sdk-scaleway --features control,blocking-rustls
cargo add cloud-sdk --no-default-features
```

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
a documented version explicitly. Registry distribution uses `registry` and
Generative APIs use `generative-apis`. A control route can share the same
service ID as a data endpoint. Credentials must also match the destination
and audience; the service ID alone never authorizes a request.

Use the [endpoint policy](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_ENDPOINTS.md)
to bind a location, resource and project to a destination. A URL returned
by an API is metadata, not permission to send a credential there.

With `alloc`, [credentials](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_CREDENTIALS.md)
support ingestion from mutable storage, account and origin bindings,
explicit rotation and revocation. Select the credential family required by
the operation. Rotating a local credential does not revoke a remote key.

## List projects

Enable `control` and `blocking-rustls` for this example. The caller supplies
the current Unix time and one organization's ID. The SDK will not guess
an account, switch regions or silently fetch more pages.

For version discovery, bounded multi-page reads and job polling, see the
[client guide](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_CLIENT.md).
The [cross-service recipes](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_RECIPES.md)
show how to keep identity and locality consistent between clients. For
Functions, approve the [archive transfer](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_FUNCTION_ARCHIVES.md)
separately from deployment.

```no_run
# #[cfg(all(feature = "control", feature = "blocking-rustls"))]
fn count_projects(organization: &str, key: &mut [u8], now: u64)
    -> Result<usize, Box<dyn core::error::Error>>
{
    use cloud_sdk_scaleway::{
        control::{ControlClient, Intent, Operation, RequestTimeouts,
            account::v3::project::{ListProjects, ListProjectsResponse},
            execute::WallClockTimestamp},
        credentials::XAuthToken,
        identity::{AccountScope, Locality, OrganizationId},
    };
    use core::time::Duration;

    let token = XAuthToken::from_mut_bytes(key)?;
    let scope = AccountScope::Organization(OrganizationId::new(organization)?);
    let bounds = RequestTimeouts::new(Duration::from_secs(15), Duration::from_secs(5))?;
    let client = ControlClient::blocking(ListProjects::route(Locality::Global)?, scope, token, bounds)?;
    let request = ListProjects::request(organization)?.with(ListProjects::PAGE_SIZE, 25)?;
    let page = client.read_blocking(
        &request, Intent::default(), WallClockTimestamp::new(now),
        &mut vec![0; 524_288], &mut [0; 8192],
    )?;
    let projects = page.data()?.get(ListProjectsResponse::PROJECTS)?.required()?;
    Ok(projects.iter().len())
}
```

With `control` and `async-rustls`, use `asynchronous` with `read_async`
or `read_local_async`. Neither read helper can send a mutation or a billable
read. See [control operations](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_CONTROL.md)
and [account policy](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_ACCOUNT.md)
for approval, scope, field handling and success validation.

## Read Edge Services nodes

The `blocking-rustls` feature enables this global, unpaginated read. The
SDK binds the service, beta version and origin before injecting a single
`X-Auth-Token`. Pass the secret key, not the access key or a header string.

```no_run
# #[cfg(feature = "blocking-rustls")]
fn nodes(key: &mut [u8]) -> Result<(), Box<dyn core::error::Error>> {
    use cloud_sdk_scaleway::{
        control::{ControlClient, RequestTimeouts, edge_route},
        credentials::XAuthToken,
        identity::AccountScope,
    };
    use core::time::Duration;

    let token = XAuthToken::from_mut_bytes(key)?; // clears the input
    let timeouts = RequestTimeouts::new(Duration::from_secs(15), Duration::from_secs(5))?;
    let client = ControlClient::blocking(edge_route()?, AccountScope::Unscoped, token, timeouts)?;
    let mut body = vec![0; 524_288];
    let nodes = client.list_edge_nodes(&mut body, &mut [0; 8192])?;
    println!("{} edge addresses", nodes.addresses().len());
    Ok(())
}
```

With `async-rustls` and a running Tokio runtime, use
`ControlClient::asynchronous` and await `list_edge_nodes_async` or
`list_edge_nodes_local`. The built-in clients share rotation through
`rotate_token`. They take ownership of an explicit token; an independent
`Credentials` owner cannot revoke that token. Neither client retries.

## Features

The remote SDK manages Instance user data and IAM SCIM configuration and
tokens. In-VM metadata access and identity-provider synchronization are
[separate integrations](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_SCOPE_RESEARCH.md#additional-http-surfaces).

The default build uses `no_std` and has no allocator, runtime or network
client requirement. `alloc` enables allocation-backed SDK facilities. `serde`
adds exact wire-version serialization; `std` enables standard-library
support without selecting a network client.

`sigv4` enables [Signature Version 4](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_SIGNING.md)
for prepared S3, SQS and SNS requests without an implicit clock or credential
lookup. Presigned URLs grant access and must be kept out of logs.

For [Generative APIs](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_GENERATIVE.md), use `generative` and a service-scoped bearer token. Execution of a priced request needs a cost decision.

Use `ingestion` for bounded [HTTP telemetry uploads](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_INGESTION.md). Authorization and the paid-write budget are explicit.

Enable `remote-read` for [Cockpit Remote Read](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_REMOTE_READ.md) with bounded Snappy decoding and protobuf sample validation.

The `cockpit` feature provides [metrics, log and trace queries and administration](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_COCKPIT.md). Use a separate data-source token with only the required grants, never a control-plane credential.

Enable `topics` for [signed topic requests](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_TOPICS.md). Publication and subscription are independent permissions. Review destinations before confirming delivery.

Enable `queues` for [signed queue requests](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_QUEUES.md). Use project- and region-scoped messaging credentials, not control-plane keys.

`registry` enables the [Distribution v2 client](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_REGISTRY.md)
for digest-checked pulls and explicit upload sessions, separately from
registry administration under `control`.

`s3` enables the [Object Storage API](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_STORAGE.md)
with explicit regional addressing, signed operation checks and no implicit
transport or automatic retry.

`alloc` also enables bounded response inspection in `wire::json`. Use
`with_text` or `with_number` to inspect protected values in a callback.
`xml`, `aws-query`, `multipart` and `sse` are independent, allocation-free
protocol codecs. Parsing a response does not itself establish success.

`progress` provides caller-driven numbered and cursor pagination, scoped
rate gates and response header parsing with no default retries or sleeps.
Choose the operation's declared count source and bound the whole traversal
as well as individual responses.

[Project roadmap](https://github.com/valkyoth/cloud-sdk/blob/main/docs/scaleway-commit-plan.md)
and [coverage policy](https://github.com/valkyoth/cloud-sdk/blob/main/docs/SCALEWAY_COVERAGE.md).
