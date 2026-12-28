# Scaleway Web Hosting

Enable [typed control](SCALEWAY_CONTROL.md). C60 covers the 22
[Hosting](https://www.scaleway.com/en/developers/api/webhosting/hosting/v1/schema.yml),
[Offer](https://www.scaleway.com/en/developers/api/webhosting/offer/v1/schema.yml)
and [Backup](https://www.scaleway.com/en/developers/api/webhosting/backup/v1/schema.yml)
operations in `control::webhosting::v1`. All requests use `X-Auth-Token`
at `https://api.scaleway.com/webhosting/v1/regions/{region}`. Use `fr-par`,
`nl-ams` or `pl-waw`: the path enums, [pinned SDK](https://github.com/scaleway/scaleway-sdk-go/blob/38737a87b19ff8b28890d249267979fbbcd2b663/api/webhosting/v1/webhosting_sdk.go)
and [regional availability](https://www.scaleway.com/en/product-availability-by-region/)
agree, despite older Paris-only prose. No fallback across regions or panels.

## Scope and approval

```rust
use cloud_sdk_scaleway::control::{
    Intent, Operation, hosting::HostingReview,
    webhosting::v1::hosting::GetHosting,
};
use cloud_sdk_scaleway::identity::{AccountScope, Locality, ProjectId, Region};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let id = "33333333-3333-4333-8333-333333333333";
let request = GetHosting::request(id)?;
let route = GetHosting::route(Locality::Regional(Region::FrPar))?;
let review = HostingReview::for_operation::<GetHosting>(
    AccountScope::Project(project), Region::FrPar, Some(id));
let intent = Intent::default().hosting(&review).sensitive();
# let _ = (request, route, intent);
# Ok::<(), Box<dyn core::error::Error>>(())
```

`Intent::hosting` replaces any prior product approval. Match operation,
project, region and, where targeted, hosting UUID. GetHosting establishes
an observation, not a lock. For other hosting-specific calls, use
`.current(&plan, main_username)` with the fresh hosting view and a
separately confirmed main panel account. Verify project and optional
organization, SRN, status, offer, domain and protection before relying on
returned data. Check current resource ownership, usage and IAM separately.
Some responses do not echo the parent. Keep their results with the exact
request scope, not just an ID, and independently establish provenance
before using them in reviews. No automatic discovery or polling.

Use [control execution](SCALEWAY_CONTROL_EXECUTION.md) in blocking,
Send async or local async mode. Sensitive calls require `.sensitive()`;
a review is not an execution permit. Inspect the exact request privately,
check remote preconditions and separately authorize the
[decision and cost ceiling](SCALEWAY_WORKFLOWS.md). For cancellation,
timeout or unknown delivery retain the dispatch handle. Reconcile from
independent observations before issuing any new permit. A successful
HTTP response with a decode error does not disprove a committed change.
Re-list before ordering again; check current charges, session issuance,
password validity, pending jobs and retained data. No implicit retries,
cleanup, panel login, email retrieval, redirects or credential forwarding.

## Plans and costs

- ListHostings requires an explicit project filter, or organization for
  organization-only inventory. GetHosting is sensitive; GetResourceSummary
  returns counts, not a deletion precondition. Bound each traversal and
  preserve all filters. Page-number lists start at one with at most 100
  entries per page and a body total.
- ListOffers optionally takes an existing hosting ID. Use the actual scoped
  catalog view for changes. Bind `HostingOffer` to that hosting, or use
  `None` for an initial order. Check available panels, language, end of life,
  option quotas, usage including storage and your currency-specific limits.
  Compare base plus selected quantity times unit price, and each
  commitment including its renewal chain, in integer billionths. These
  checks are not a tax calculation, payment authorization or reservation.
- CreateHosting is sensitive and billable. Select an independently owned,
  DNS-validated custom domain or an available free prefix (or both), a
  reviewed email recipient and welcome-message choice. The
  [order guide](https://www.scaleway.com/en/docs/webhosting/how-to/order-webhosting/)
  describes credential delivery. A custom domain does not by itself
  approve DNS changes. Do not mix the legacy `domain_configuration` and
  `auto_config_domain_dns` forms. Approve nameserver, web and mail changes
  separately from wholesale record replacement.
- UpdateHosting is sensitive, billable and destructive. Omitting a field
  preserves it; `tags: []` clears tags. Null writes do not authorize a
  change. Isolate protection removal. Review renewal and expiry explicitly:
  `delete_hosting_after_commitment` can destroy all data at term end.
  Use MigrateControlPanel for a reviewed billable destructive panel change.
  Specifying the same panel still moves the hosting to another server.
- AddCustomDomain attaches an alias; RemoveCustomDomain detaches it.
  UpdateHostingFreeDomain replaces the free name. DeleteHostingDomains
  destroys the selected additional domains **and** dependent DNS, FTP and
  mail services. Confirm all dependencies first; the main domain is not
  eligible for that operation.
- ResetHosting wipes files, email and databases and reprovisions the plan.
  DeleteHosting is billable and destructive. In the pinned contract deletion
  is deferred until month end. Do not equate `deleting` with removal.
  Check commitments instead of assuming termination cancels outstanding
  charges. `hosting_state()` observes provisioning, not DNS validation or
  finished deletion. Unknown, incomplete or locked states are not success.

## Panel handoff

CreateSession is a sensitive mutation. Approve an independent canonical
HTTPS dashboard origin, including the port when nonstandard. The current
dashboard and returned URL must agree with it. A session is a protected
one-time link, never a request target for the provider client. Webmail and
logo URLs are distinct, untrusted metadata. ResetHostingPassword is a
sensitive destructive mutation: coordinate independently with the owner.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, webhosting::v1::hosting::CreateSession,
};

fn handoff(result: ControlResponse<CreateSession>, use_once: impl FnOnce(&str))
    -> Result<(), ContractError> {
    result.with_hosting_session(use_once)
}
```

```rust
use cloud_sdk_scaleway::control::{
    ContractError, View, webhosting::v1::hosting::HostingUser,
};

fn inspect(user: View<'_, HostingUser>, scratch: &mut [u8], use_once: impl FnOnce(&[u8]))
    -> Result<(), ContractError> {
    user.with_hosting_password(scratch, use_once)
}
```

The same password callback exists on `ResetHostingPasswordResponse`.
It decodes `one_time_password_b64` (at most 1024 decoded bytes), rejects
conflicting deprecated plaintext and supports legacy plaintext alone.
Scratch is cleared even on error. Do not retain, log or reserialize
credentials or copy panel sessions into control requests. Keep copies
made inside callbacks in protected caller-owned storage.

## Backup and recovery

All seven Backup operations are sensitive. ListBackups and GetBackup
select a snapshot. ListBackupItems takes `backup_id` in the query and
returns grouped items, not a cursor. Verify the hosting and count from
the same inventory. Never treat returned item names as filesystem paths.
The adapter bounds groups to 16, items to 512 and a restoration request
to 128 selected IDs.

RestoreBackup and RestoreBackupItems overwrite data. Supply a
`HostingRestore` with an active snapshot, confirmed owner, independent
byte ceiling and either a full-restore decision or selected IDs with
matching inventory. Check available storage and the applicable backup
service first: the [Web Hosting CLI](https://www.scaleway.com/en/developers/cli/webhosting)
documents restoration for cPanel and WordPress. Partial restore sends
only the item IDs, never a fabricated backup path. Use the resulting
progress ID with GetProgress; ListRecentProgresses is a separate
non-paginated observation. `hosting_progress()` distinguishes partial,
failed, running, completed and unknown. Check individual outcomes even
at 100 percent; never automatically repeat a partial restore.
