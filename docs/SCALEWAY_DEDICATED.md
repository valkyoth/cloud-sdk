# Scaleway Dedibox and VPS

Enable `cloud-sdk-scaleway/control`. Use only the [typed control client](SCALEWAY_CONTROL.md)
bound to `api.scaleway.com`, the selected operation, account and locality with
the Scaleway token profile. This is not a Dedibox console login, a legacy
Online.net API, an Instance call or access to a returned console URL. No SDK
executes requests on behalf of this provider. The examples below run offline.

## C39: Inventory

The [Phoenix schema](https://www.scaleway.com/en/developers/api/dedibox/v1/schema.yml)
and the [reviewed SDK-only operations](../provider-drift/scaleway/experimental/review.md)
are distinct. Check eligibility independently, including an existing linked
Dedibox account where required. Bind a separately reviewed, typed request with
`DedicatedReview::for_request` and `Intent::dedicated`. The binding includes
the ledger identity, eligibility family, account, locality, named fields and
ordered array elements. A different product approval replaces it. It is not
proof of IAM, remote state or resource ownership.

```rust
use cloud_sdk_scaleway::control::{
    DedicatedAccess, DedicatedReview, Intent, Operation, dedibox::v1::api::GetServer,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, OrganizationId, ProjectId, Zone};

let account = AccountScope::OrganizationProject {
    organization: OrganizationId::new("22222222-2222-4222-8222-222222222222")?,
    project: ProjectId::new("11111111-1111-4111-8111-111111111111")?,
};
let locality = Locality::Zonal(Zone::FrPar1);
let route = GetServer::route(locality)?;
let expected = GetServer::request(42)?;
let review = DedicatedReview::for_request(DedicatedAccess::Phoenix, account, locality, &expected);
let intent = Intent::default().dedicated(&review).sensitive();
let request = GetServer::request(42)?;
// Bind the trusted transport to route and account before reading with request and intent.
assert_eq!(route.locality(), locality);
assert_eq!(format!("{request:?}"), "Record([redacted])");
# let _ = intent;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Use `read_blocking`, `read_async` (Send), or `read_local_async`. Supply a
trusted organization **and** project, and set `PROJECT_ID` on every read
that exposes that filter. A path-only request cannot transmit an invented
project parameter. Independently confirm the target belongs to that account
before reading, particularly for financial files and server subresources
without parent or account echoes. The SDK rejects conflicting ownership,
zone and ID echoes when modeled. It cannot authenticate an omitted parent.

| `DedicatedAccess` | Module under `control` | Reads and caller checks |
| --- | --- | --- |
| `Phoenix` | `dedibox::v1::api` | 20 zonal reads. Use `fr-par-1`, `fr-par-2` or `nl-ams-1`. Servers, disks, events, recovery, failover, quota, service and offer inventory. |
| `Billing` | `dedibox::v1::billing` | 7 global reads. Financial authority required. `CanOrder` is advisory, never an order permit. |
| `Ipv6` | `dedibox::v1::i_pv6_block` | 4 global reads. `GetIPv6Block` selects the first block; only the available-subnets path takes a block ID. Check quota and delegation. |
| `Rpn` | `dedibox::v1::rpn` | 2 global reads. Verify equipment capability. Select at most one generation for status. |
| `San` | `dedibox::v1::rpn_san` | 4 global reads. Verify private connectivity and SAN entitlement. Distinguish server IP from RPN v2 subnet. |
| `RpnV1` | `dedibox::v1::rpn_v1` | 6 global reads. Distinguish SAN server, server, group and invitation member IDs. |
| `RpnV2` | `dedibox::v1::rpn_v2` | 5 global reads. Group and log identity, membership kind, VLAN and optional v1 compatibility. |
| `Vps` | `vps::v1::vps` | 6 global reads. Separate VPS entitlement. Servers, offers, OS and locations. |

Every family except Phoenix also needs `Intent::experimental()`. These are
[customer SDK contracts](SCALEWAY_SDK_EXPERIMENTAL.md), not published HTTP
guarantees. Phoenix JSON reads require 200. Experimental JSON reads accept
2xx with a checked JSON object, not an empty body or a redirect.

- Use positive `u64` Dedibox IDs, not UUIDs. Response IDs may be numbers
  or canonical decimal strings. The offer's `id` is the product identifier;
  `offer_id` on that response is the original Dedibox ID. For `ListOS`
  supply a compatible server or offer, never both. `GetOS` additionally
  requires `server_id` in the query. Pass separate `SOLD_IN` elements;
  the renderer emits a single CSV value.
- VPS identifiers are opaque, bounded path-safe strings. Use exactly one
  scope on `ListServers`: `PROJECT_ID` with project scope, or
  `ORGANIZATION_ID` with organization-only scope for deliberate wide reads.
  An optional SRN must also pass the shared SRN grammar (UUID leaf), have
  the correct VPS kind and match the opaque ID. An ID alone need not be a UUID.
- Add `.sensitive()` for Phoenix server detail, events, ordered service,
  services, BMC, backup, install and rescue, all billing, SAN detail and IP
  lists, all RPN v1/v2 reads and VPS server list/detail. Treat **all** data
  as private. Never log credentials, console URLs, memberships or files.
  Protect caller copies and clear them promptly. Do not follow a returned
  URL, execute received regexes, or save a supplied filename as a path.
  Invoice and refund downloads are JSON File envelopes with nonempty base64,
  limited to PDF or binary media; neither the name nor type proves file safety.
- Use [bounded pagination](SCALEWAY_PAGINATION.md) for `page`/`page_size`,
  positive pages and at most 100 records. Inspect `response.page()`.
  Unpaged IPv6 and SAN IP lists require a matching total. The shared body cap
  is 8 MiB with a depth-limited JSON decoder. Local limits include 128 disks
  per RAID report, 32 arrays, 64 CPUs, 16 RAID controllers, 128 nested options
  per level and 256 immediate IPv6 children. Oversize or inconsistent results
  fail as a whole; no prefix of a failed response is usable.
- This is a conservative local policy: nested foreign-account resources,
  incomplete identity evidence, noncanonical prefixes or unsupported
  download media can be rejected even on a provider success. Recheck account,
  filters and evidence before retrying. Never infer ownership from a display
  name or from equal integers across products.

The [offline fixtures](../crates/cloud-sdk-scaleway/src/control/api/tests/dedicated.rs)
use independent literal HTTP targets and synthetic payloads in all three modes.
