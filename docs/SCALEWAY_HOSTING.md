# Scaleway Web Hosting

Enable [typed control](SCALEWAY_CONTROL.md). C60 covers the 22
[Hosting](https://www.scaleway.com/en/developers/api/webhosting/hosting/v1/schema.yml),
[Offer](https://www.scaleway.com/en/developers/api/webhosting/offer/v1/schema.yml)
and [Backup](https://www.scaleway.com/en/developers/api/webhosting/backup/v1/schema.yml)
operations in `control::webhosting::v1`. All requests use `X-Auth-Token`
at `https://api.scaleway.com/webhosting/v1/regions/{region}`. Use `fr-par`,
`nl-ams` or `pl-waw`: the path enums, [pinned SDK](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/webhosting/v1/webhosting_sdk.go)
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
  eligible for that operation. If the service supplies only a free prefix,
  a matching first label blocks domain and website deletion. A prefix match
  alone never authorizes resetting or deleting the hosting plan.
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


## Hosting services

C61 adds 31 operations: 11 [database and user](https://www.scaleway.com/en/developers/api/webhosting/database/v1/schema.yml),
four [FTP](https://www.scaleway.com/en/developers/api/webhosting/ftp-account/v1/schema.yml),
four [mail](https://www.scaleway.com/en/developers/api/webhosting/mail-account/v1/schema.yml),
four [website](https://www.scaleway.com/en/developers/api/webhosting/website/v1/schema.yml),
five [DNS](https://www.scaleway.com/en/developers/api/webhosting/dns/v1/schema.yml),
two [free domain](https://www.scaleway.com/en/developers/api/webhosting/free-domain/v1/schema.yml)
and one experimental [control panel](https://www.scaleway.com/en/developers/api/webhosting/control-panel/v1/schema.yml)
operation. All use the same regional **control** route, never an address
returned by a service. None is a database connection, mail delivery, FTP
transfer, DNS resolver, website fetch, or native panel client.

Use `HostingReview::service` after selecting the operation and current
hosting. It replaces any previous `HostingChange`. Ordinary inventories
without a target use `HostingService::List` or the default `Observe`.
A `Filter` is required for domain-filtered FTP or mail inventories.
Check every page, including its body total, and bound total resources and
time. Duplicate checks within a response cannot detect duplicates across
pages. Validate any echoed organization, project, region and hosting ID.
Where the schema omits them, keep the response together with its original
request and review. A typed view cannot prove its provenance or freshness.

### Database grants

ListDatabases and ListDatabaseUsers are distinct from GetDatabase and
GetDatabaseUser. All are sensitive. Use final database/user names in a
review. On cPanel, creation permits the exact name or the suffix after
`<main_username>_`. The prefix counts toward the 64-character database
and 32-character username limits. Never invent prefixes for another panel.
The [console flow](https://www.scaleway.com/en/docs/webhosting/how-to/manage-databases/)
offers creation with a new or existing user. The pinned API makes both
link fields optional and mutually exclusive: use `HostingGrant::None`
for **no** grant, `New` for a nested user and guarded password, or
`Existing` with the current observed user. Do not send explicit nulls.

```rust
use cloud_sdk_scaleway::control::{
    Intent, View, hosting::{HostingAccess, HostingReview, HostingService},
    webhosting::v1::{
        database::{AssignDatabaseUser as Assign, Database, DatabaseUser},
        hosting::Hosting,
    },
};
use cloud_sdk_scaleway::identity::{AccountScope, Region};

fn select<'a>(scope: AccountScope<'a>, host: &'a str, plan: &'a View<'a, Hosting>,
              db: &'a View<'a, Database>, user: &'a View<'a, DatabaseUser>)
    -> HostingReview<'a> {
    HostingReview::for_operation::<Assign>(scope, Region::FrPar, Some(host))
        .current(plan, "owner")
        .service(HostingService::Access(HostingAccess {
            database: "owner_inventory", username: "owner_editor",
            resource: db, user,
        }))
}
let request = Assign::request("33333333-3333-4333-8333-333333333333",
                              "owner_inventory", "owner_editor")?;
fn approve<'a>(review: &'a HostingReview<'a>) -> Intent<'a> {
    Intent::default().hosting(review).sensitive()
}
# let _ = (request, select, approve);
# Ok::<(), Box<dyn core::error::Error>>(())
```

AssignDatabaseUser requires the edge absent on both sides;
UnassignDatabaseUser requires it present on both. Compare the returned
user's **entire** grant set after the change. ChangeDatabaseUserPassword
must preserve it. Check the graph again independently: a receipt is not
a fresh observation of both endpoints. Membership lists are limited to
128 entries each; an absent list is not proof of no grants. DeleteDatabase
and DeleteDatabaseUser require empty dependencies, unprotected hosting
and separate destructive approval. Verify backups and dependent applications
independently. Both deletes return JSON, not an empty success.
CreateDatabaseUser, GetDatabaseUser and password change use
`databases-users`; list and delete use `database-users`. Never substitute
one path spelling for the other.

### Account credentials

CreateFtpAccount, CreateMailAccount, CreateDatabaseUser and password
changes use sensitive JSON inputs, not a second auth header. Guard the
input for the entire call, including awaited work. The local policy
accepts UTF-8 of at least 12 characters and at most 256 bytes without
controls or surrounding whitespace. The service may impose stricter
rules. Direct string inputs remain caller-owned; the SDK cannot erase
unguarded copies. Service credentials must be distinct from control
tokens, initial panel passwords and one-time session URLs.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Record, hosting::HostingPassword,
    webhosting::v1::ftp_account::CreateFtpAccount,
};

fn submit(bytes: &mut [u8],
          send: impl FnOnce(Record<'_, CreateFtpAccount>) -> Result<(), ContractError>)
    -> Result<(), ContractError> {
    let password = HostingPassword::new(bytes)?;
    let request = CreateFtpAccount::request(
        "33333333-3333-4333-8333-333333333333",
        "uploads", "public_html/incoming", password.expose()?)?;
    send(request)
}
```

- [FTP](https://www.scaleway.com/en/docs/webhosting/how-to/manage-ftp-accounts/):
  list and review the exact login and directory. Use a simple relative
  directory or a child of `/home/<main_username>/`. Reject empty, hidden,
  traversal, escaped and foreign-root components. Never infer the effective
  permissions or symlink destination from the spelling alone. The main
  account is not a target for password change or removal here. A bare
  username in a filtered list does not itself echo the domain.
- Mail: the local part and hosted domain together identify a mailbox.
  Use an observed primary name, or the ListWebsites review and row for
  an additional site. Review delivery exposure, retention and aliases.
  ChangeMailAccountPassword and RemoveMailAccount use POST with the
  identity in the body. RemoveFtpAccount uses DELETE with the username
  in the path. Both removal responses describe accounts. Re-list to
  reconcile; never infer that files or stored mail have been erased.
- Bind a fresh typed account view for rotation and removal. Do not supply
  a prior row to create an account. A password change may have taken
  effect despite an interrupted call; do not retry automatically.


### Domains and exposure

SearchDomains and GetDomain require a project query. Availability, price
or `can_create_hosting` are observations, not purchase or DNS authority.
CheckUserOwnsDomain uses POST **with** the project in JSON. Retain the
check review with its boolean response. Bind both to the same project,
region and domain as GetDomain in `HostingZone`. Check the DNS zone at
a label boundary; a matching text suffix alone is insufficient.
ListFreeRootDomains has a numeric 32-bit total. Supply the actual page,
chosen root and a single prefix to CheckFreeDomainAvailability.
An available result is not a reservation or permission to replace a name.

GetDomainDnsRecords and SyncDomainDnsRecords carry **only a domain**
in the path. Supply the hosting ID, current plan and main user in the
review anyway. Bind the domain to that plan or an observed secondary site.
Synchronizing requires independent ownership evidence, an unprotected
hosting and destructive approval. Never mix automatic configuration
with deprecated flags or custom records. Approve explicit `none` to
disable configuration. Treat name-server changes and wholesale record
replacement as distinct decisions. For custom records, review the exact
name/type pairs and require an unchanged automatic configuration in the
receipt. A valid aggregate must contain the selected records. This does
not prove propagation. Preserve invalid or pending observations, then
reconcile independently. Never execute or import returned `raw_data`.
The local limits are 128 records, 16 nameservers and 4096 bytes per TXT
or raw record.

CreateWebsite publishes a domain. Check ownership first. Reconcile
ListWebsites, directory and `ssl_status` before serving traffic: an
accepted site may lack TLS. ResetWebsite destroys content and configuration
and can expose a default page; it sends `{}` and returns the website.
DeleteWebsite is only for a reviewed additional website and returns 204
with no body. For both, bind `HostingWipe` to the observed site and path,
verify an independent backup and explicitly confirm **zero** linked
mailboxes, overlapping FTP roots or other storage consumers. These counts
are caller evidence from complete inventories, not inferred from one page.
A website change is not a hosting-plan deletion or a DNS ownership change.

### Experimental panels

```rust
use cloud_sdk_scaleway::control::{
    Intent, hosting::HostingReview,
    webhosting::v1::control_panel::ListControlPanels as List,
};
use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region};

let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let review = HostingReview::for_operation::<List>(
    AccountScope::Project(project), Region::FrPar, None);
let intent = Intent::default().hosting(&review).experimental();
let request = List::request()?.with(List::PAGE, 1)?.with(List::PAGE_SIZE, 10)?;
# let _ = (intent, request);
# Ok::<(), Box<dyn core::error::Error>>(())
```

ListControlPanels is SDK-backed and admitted as **experimental** in the
[contract ledger](../provider-drift/scaleway/contracts.jsonl). Catalog
availability and languages are observations, not a session or authorization
to order a particular offer. Never open a logo URL automatically. The
separate unlisted Web Hosting Dedibox schema is
[tracked for drift only](SCALEWAY_SOURCE_INVENTORY.md), with no
callable operation in the ledger. A `dedibox` provider value on a
hosting does not change the endpoint, authorize a Dedibox API request,
or justify forwarding credentials.
