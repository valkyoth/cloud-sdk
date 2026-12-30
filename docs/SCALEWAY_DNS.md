# Scaleway DNS and Domain Registration

With feature `control` use `cloud_sdk_scaleway::control::domain::v2beta1`.
C59 covers 24 `Api` and 31 `RegistrarApi` global public beta operations, all
at `api.scaleway.com/domain/v2beta1`. No SDK-only or other version fallback.
For domain suggestions use `SearchAvailableDomains`. The separate
[SuggestionApi](SCALEWAY_SCOPE_RESEARCH.md#4-domains-v2beta1-suggestions)
is unlisted and [tracked only for drift](SCALEWAY_SOURCE_INVENTORY.md).
There is no callable `ListSuggestions` route.

## Evidence

[Provider inventory](../provider-drift/scaleway/inventory.json), observed
2026-12-30, documentation build `v1.9523.0`. References below to operations,
component names and quickstart steps identify the pinned public documents:

- [DNS zones and records, Api](https://www.scaleway.com/en/developers/api/domains-and-dns/v2beta1/schema.yml)
  SHA-256 `1d79cf49a39c30e82bf688f0aa6839eb28915d09529d015d7fb11798bfb57fd7`.
- [Domain names, RegistrarApi](https://www.scaleway.com/en/developers/api/domains-and-dns/registrar/v2beta1/schema.yml)
  SHA-256 `be5eaf5b8c4fbca4cdefc01ee17d5166ac50e9b591789687b93c27081c04342d`.
- [Go domain SDK, 5b23725a](https://github.com/scaleway/scaleway-sdk-go/blob/5b23725addde5feee4fea5c961c1191f08f79402/api/domain/v2beta1/domain_sdk.go)
  corroborates the service paths, generated request models, repeated filters
  and map values such as `Tld.Offers` and `Tld.Specifications`. See also
  [Python v2beta1 types, 39bcd444](https://github.com/scaleway/scaleway-sdk-python/blob/50a9355af28be8ff96c49e2db36ecbe334da2436/scaleway-async/scaleway_async/domain/v2beta1/types.py).
  These are offline evidence, not alternate transports. The versioned operation
  schemas take precedence over older prose or examples.

## Operation matrix

These are the supported ledger decisions. GET and DELETE have no body.
POST, PATCH and PUT send JSON, including `{}` for parameterless actions.
Success is JSON 200, except `DeleteDNSZoneTsigKey`, empty 204. A checked
response need not mean a completed operation.

- S: `Intent::sensitive()` is mandatory, including on the indicated writes.
- P: fresh `RemoteState::Satisfied` required for dispatch. Also required for
  `CloneDNSZone` with `overwrite=true` even though its static row is Mutation.
- L: `page` starts at 1, `page_size` is 1 through 100 and `total_count` is
  in the body. `ControlResponse::page` validates the collection. Repeated
  filters use repeated keys. Bound pages, items, bytes and time independently;
  a partial traversal does not prove absence.
- A named change requires an exact `DnsReview` in addition to the workflow
  decision. A dash in that column means no product approval is required.

### DNS (`api`)

| Operation | Method and relative path | Risk | Flags | `DnsChange` |
| --- | --- | --- | --- | --- |
| `ClearDNSZoneRecords` | `DELETE /dns-zones/{dns_zone}/records` | Destructive | P | `Clear` |
| `CloneDNSZone` | `POST /dns-zones/{dns_zone}/clone` | Mutation | - | `Clone` / `Overwrite` |
| `CreateDNSZone` | `POST /dns-zones` | Mutation | - | `CreateZone` |
| `CreateSSLCertificate` | `POST /ssl-certificates` | Mutation | S P | `Issue` |
| `DeleteDNSZone` | `DELETE /dns-zones/{dns_zone}` | Destructive | P | `DeleteZone` |
| `DeleteDNSZoneTsigKey` | `DELETE /dns-zones/{dns_zone}/tsig-key` | Destructive | P | `DeleteTsig` |
| `DeleteSSLCertificate` | `DELETE /ssl-certificates/{dns_zone}` | Destructive | P | `DeleteCertificate` |
| `ExportRawDNSZone` | `GET /dns-zones/{dns_zone}/raw` | Read | S | `Export` |
| `GetDNSZoneTsigKey` | `GET /dns-zones/{dns_zone}/tsig-key` | Read | S | `ReadSecret` |
| `GetDNSZoneVersionDiff` | `GET /dns-zones/version/{dns_zone_version_id}/diff` | Read | S | `Inspect` |
| `GetSSLCertificate` | `GET /ssl-certificates/{dns_zone}` | Read | S | `ReadSecret` |
| `ImportProviderDNSZone` | `POST /dns-zones/{dns_zone}/import-provider` | Destructive | S P | `ProviderImport` |
| `ImportRawDNSZone` | `POST /dns-zones/{dns_zone}/raw` | Destructive | S P | `Import` / `Axfr` |
| `ListDNSZoneNameservers` | `GET /dns-zones/{dns_zone}/nameservers` | Read | - | - |
| `ListDNSZoneRecords` | `GET /dns-zones/{dns_zone}/records` | Read | S L | `Inspect` |
| `ListDNSZoneVersionRecords` | `GET /dns-zones/version/{dns_zone_version_id}` | Read | S L | `Inspect` |
| `ListDNSZoneVersions` | `GET /dns-zones/{dns_zone}/versions` | Read | L | - |
| `ListDNSZones` | `GET /dns-zones` | Read | L | - |
| `ListSSLCertificates` | `GET /ssl-certificates` | Read | S L | `ReadSecret` |
| `RefreshDNSZone` | `POST /dns-zones/{dns_zone}/refresh` | Mutation | P | `Refresh` / `Recreate` |
| `RestoreDNSZoneVersion` | `POST /dns-zones/version/{dns_zone_version_id}/restore` | Destructive | P | `Restore` |
| `UpdateDNSZone` | `PATCH /dns-zones/{dns_zone}` | Mutation | P | `Rename` |
| `UpdateDNSZoneNameservers` | `PUT /dns-zones/{dns_zone}/nameservers` | Destructive | P | `Delegate` |
| `UpdateDNSZoneRecords` | `PATCH /dns-zones/{dns_zone}/records` | Destructive | S P | `Edit` |

### Domain names (`registrar`)

| Operation | Method and relative path | Risk | Flags | `DnsChange` |
| --- | --- | --- | --- | --- |
| `BuyDomains` | `POST /buy-domains` | BillableMutation | S P | `Buy` |
| `CheckContactsCompatibility` | `POST /check-contacts-compatibility` | Mutation | S | `CheckContacts` |
| `CreateContact` | `POST /contacts` | Mutation | S | `CreateContact` |
| `CreateDomainHost` | `POST /domains/{domain}/hosts` | Mutation | - | `CreateHost` |
| `DeleteDomainHost` | `DELETE /domains/{domain}/hosts/{name}` | Destructive | P | `DeleteHost` |
| `DeleteExternalDomain` | `DELETE /external-domains/{domain}` | Destructive | P | `RemoveExternal` |
| `DisableDomainAutoRenew` | `POST /domains/{domain}/disable-auto-renew` | BillableDestructive | S P | `StopRenewal` |
| `DisableDomainDNSSEC` | `POST /domains/{domain}/disable-dnssec` | Destructive | S P | `DisableDnssec` |
| `EnableDomainAutoRenew` | `POST /domains/{domain}/enable-auto-renew` | BillableMutation | S P | `AutoRenew` |
| `EnableDomainDNSSEC` | `POST /domains/{domain}/enable-dnssec` | Mutation | S P | `EnableDnssec` |
| `GetContact` | `GET /contacts/{contact_id}` | Read | S | - |
| `GetDomain` | `GET /domains/{domain}` | Read | S | - |
| `GetDomainAuthCode` | `GET /domains/{domain}/auth-code` | Read | S | `ReadSecret` |
| `ListContacts` | `GET /contacts` | Read | S L | - |
| `ListDomainHosts` | `GET /domains/{domain}/hosts` | Read | L | - |
| `ListDomains` | `GET /domains` | Read | S L | - |
| `ListInboundTransfers` | `GET /inbound-transfers` | Read | S L | - |
| `ListRenewableDomains` | `GET /renewable-domains` | Read | S L | - |
| `ListTasks` | `GET /tasks` | Read | S L | - |
| `ListTlds` | `GET /tlds` | Read | L | - |
| `LockDomainTransfer` | `POST /domains/{domain}/lock-transfer` | Mutation | S P | `Lock` |
| `RegisterExternalDomain` | `POST /external-domains` | Mutation | S P | `Register` |
| `RenewDomains` | `POST /renew-domains` | BillableMutation | P | `Renew` / `LateRenew` |
| `RetryInboundTransfer` | `POST /retry-inbound-transfer` | BillableDestructive | S P | `Retry` |
| `SearchAvailableDomains` | `GET /search-domains` | Read | - | - |
| `TradeDomain` | `POST /domains/{domain}/trade` | BillableDestructive | S P | `Trade` |
| `TransferInDomain` | `POST /domains/transfer-domains` | BillableDestructive | S P | `Transfer` |
| `UnlockDomainTransfer` | `POST /domains/{domain}/unlock-transfer` | Mutation | S P | `Unlock` |
| `UpdateContact` | `PATCH /contacts/{contact_id}` | Mutation | S P | `UpdateContact` |
| `UpdateDomain` | `PATCH /domains/{domain}` | Destructive | S P | `AssignContacts` |
| `UpdateDomainHost` | `PATCH /domains/{domain}/hosts/{name}` | Destructive | P | `UpdateHost` |

## Prepare a reviewed change

Bind the actual account and exact approved typed request, including path,
query, optional fields, explicit nulls versus omission, nested objects and
array order. `Intent::review_dns(&review)` replaces the previous product
approval. Approve an independent specification, never arbitrary input just
because it was received. Typed fields come from the schema, the
[SDK presence decisions](SCALEWAY_REQUIRED.md) and
[local requirements](../scripts/scaleway_catalog/dns.py).

```rust
use cloud_sdk_scaleway::{
    control::{
        ContractError, DnsChange, DnsEvidence, DnsReview, Intent,
        domain::v2beta1::api::{
            RecordInput as Entry, RecordChangeAddInput as Add,
            RecordChangeInput as Change, UpdateDNSZoneRecords as Edit,
        },
    },
    identity::{AccountScope, ProjectId},
};

fn main() -> Result<(), ContractError> {
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
        .map_err(|_| ContractError::Scope)?;
    let account = AccountScope::Project(project);
    let zone = "example.test";
    let record = Entry::object()?
        .with(Entry::NAME, "www")?
        .with(Entry::TYPE_, "A")?
        .with(Entry::DATA, "192.0.2.1")?
        .with(Entry::TTL, 600)?;
    let records = [&record];
    let add = Add::object()?.with(Add::RECORDS, &records)?;
    let change = Change::object()?.with(Change::ADD, &add)?;
    let changes = [&change];
    let expected = Edit::request(zone, &changes, true)?;
    let review = DnsReview::new(account, DnsChange::Edit, &expected)
        .evidence(DnsEvidence::Zone { zone, scaleway_ns: true });
    let intent = Intent::default().sensitive().review_dns(&review);
    let request = Edit::request(zone, &changes, true)?;
    // Prepare with the project-bound client, then independently confirm.
    let _ = (request, intent);
    Ok(())
}
```

Use `ControlClient::prepare`, privately inspect the wire plan, then
`Prepared::review`, `authorize` and **one** of `execute_blocking`,
`execute_async` or `execute_local_async`. Use the exact risk, an independent
permit context, short validity and freshly checked state. This is local
intent, not IAM authorization, proof of ownership, a lock or a server-side
compare-and-swap. No action follows automatically from a read.

Except for TLD and availability lookups, require an account. List zones,
certificates, contacts, domains, inbound transfers, renewable domains and
tasks in the selected project, or by organization for organization-only
scope where supported. The schema requires both IDs on `ListInboundTransfers`.
All assigned IDs must match scope. Only same-scope project changes are
admitted. Responses check returned ownership, parent and resource IDs,
filters and SRNs where supplied. Missing identifiers on narrow responses
(e.g. a TSIG key or empty acknowledgement) make fresh independent readback
essential. Unfamiliar states never grant permissions.

## Paging inbound transfers

`ListInboundTransfers` requires a page even for the first request. For
`ControlClient::pages`, pass `1` to the constructor and set the page size
only on the pager. This is the only selection that accepts an explicit
page. The pager preserves the project, organization and domain, advancing
one page per call against the response's `total_count`.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::{
    control::{ControlClient, Intent, PageError, PageStorage, ReadPager,
        domain::v2beta1::registrar::ListInboundTransfers},
    progress::PageLimits,
};

fn transfers<'a, T: BoundTransport>(
    client: &'a ControlClient<'a, T>, project: &'a str, organization: &'a str,
    domain: &'a str, limits: PageLimits,
) -> Result<ReadPager<'a, T, ListInboundTransfers>, PageError<core::convert::Infallible>> {
    let selection = ListInboundTransfers::request(1, project, organization, domain)
        .map_err(PageError::Contract)?;
    client.pages(selection, Intent::default().sensitive(), 25, limits, PageStorage::Numbered)
}
```

Use `next_blocking`, `next_async` or `next_local_async` until `Ok(None)`.
For a single read of a specific page, use the normal read methods instead.

## Zones and records

**Provider evidence.** Api quickstart and technical information specify
short record names, quoting of non-RFC TXT data, relative CNAME expansion,
and the write types `A AAAA CNAME CAA DNAME HTTPS MX NAPTR NS SRV SVCB
TLSA TXT`. The broader `Record.Type` enum is not evidence that every type
is writable. `UpdateDNSZoneRecords` documents add, set, delete and clear;
`RecordChange` and the set/delete `identifier` groups define the alternatives.
Both this operation and `ClearDNSZoneRecords` version edits.
`ListDNSZoneVersions` retains at most 100 versions, evicting the oldest on
further changes. `RestoreDNSZoneVersion` activates a version. `RefreshDNSZone`
reloads records and updates the SOA serial, optionally recreating zones.

**Local safeguards.** Use lowercase ASCII domain names without a terminal
dot for routes; perform trusted IDNA conversion separately. Labels are
1-63 bytes, full names at most 253. Short owners allow underscores and a
leftmost wildcard. Use the empty name for the apex. A supplied absolute
owner, ambiguous owner casing or CNAME at the apex is rejected. Record
targets allow ASCII uppercase and underscores, including validation and DKIM
labels. Case and trailing dots are preserved. Presentation, family,
TTL, priority, RRSet consistency and duplicates are checked within a
submitted record array. This is not a DNS parser, a zone-wide consistency
proof or a promise of atomicity. Review other existing records and the
effect of **every** ordered change before sending.

- Bind `DnsEvidence::Zone` for action on an existing zone, including active
  records, export, TSIG and single certificate operations. Bind a listed
  parent zone and version UUID with `DnsEvidence::Version` for version
  record reads, diff and restore. Verify the parent project before creating
  any subzone. Review both source and destination for clone and rename.
  The quickstart's split zone identity (`domain`, `subdomain`) is checked
  even if `dns_zone` is absent. Any supplied full name and SRN must agree.
- Api quickstart names `ns0.dom.scw.cloud` and `ns1.dom.scw.cloud`. Confirm
  actual default delegation independently for record operations, imports
  and export. `UpdateDNSZoneNameservers` replaces the delegation: confirm
  `coordinate_ds()` and supply glue for in-zone servers. Host glue must
  be a child of the reviewed internal domain. At most 32 nameservers and
  32 distinct addresses per entry. Check delegation and propagation later.
- Supply `disallow_new_zone_creation` explicitly. False requires
  `allow_creation()` and `DnsEvidence::Parent` for an absent child under
  an observed managed parent (Api quickstart step 8). `serial`, even zero, needs `override_serial()`.
  Use `clear_records()` for an initial clear and `replace_records()` for
  set/delete. Select exactly one UUID or `id_fields` (short name and type,
  optionally data/TTL). No stale UUID after clear. At most 256 changes,
  256 records per action, 1,024 records total, 4,096 bytes per data field.
  `return_all_records` requests a representation, not readback proof.
- Api "Going further" and `Record.HTTPServiceConfig` describe provider
  HTTP(S) checks for A/AAAA. `provider_checks()` accepts that side effect
  only for the reviewed targets. Use a simple HTTP(S) URL with a DNS host,
  no user information or custom port. `Record.ViewConfig` selects A/AAAA,
  CNAME or TXT by requester/resolver subnet; provide a network address,
  not a host with bits set. GeoIP and weighted shapes are in the schema,
  not guaranteed by the examples: verify availability before using
  `schema_routing()`. Use a single dynamic configuration. No local DNS
  queries, outbound checks or response-directed routing.

## Import, transfer and signing boundaries

**Provider evidence.** Api `ImportRawDNSZone` defines one `source`:
`bind_source.content` is text, or `axfr_source.name_server` plus an optional
`tsig_key` (`ImportRawDNSZoneRequest.TsigKey`: `name`, `key`, `algorithm`).
The top-level `content` and `format` are deprecated. `GetDNSZoneTsigKey`
retrieves key information for AXFR. `DeleteDNSZoneTsigKey` is permanent.
`ImportProviderDNSZone` is a separate replacement with `online_v1.token`.
`ExportRawDNSZone` returns a JSON `File`, not an HTTP zonefile stream.
The `SSLCertificate` model includes private key and chain, even in the
list's item type; `DeleteSSLCertificate` is permanent.

**Local safeguards.** Bind the source and mode explicitly. Supply a complete
TSIG object from a separately authorized source, or confirm `without_tsig()`
for an authorized unsigned source. No inferred algorithm or key encoding.
Scaleway performs any AXFR or provider import. The SDK never opens a DNS
connection, signs or verifies a message, opens a local file, imports from a
URL, installs a certificate or forwards a control credential anywhere else.
No proof of the remote server's authority follows from syntactic checks.

Use `with_dns_zone_file` with caller scratch for bounded Base64 decoding and
a scoped UTF-8 view. Scratch is cleared on exit. Local file limits: 128 KiB,
4,096 lines, 4,096 bytes per line; require record content and reject unknown
loader directives, including includes and generation. On import, an explicit
`$ORIGIN` must be absolute and agree with the reviewed zone. This is a bounded preflight,
not a BIND interpreter. Independently validate the full file, origin and
resulting records. A successful export never approves an import.

## DNSSEC and external registration

**Provider evidence.** Api quickstart steps 3-5 and 9 describe external
ownership validation, delegation and DNSSEC coordination. Register an
external name, then arrange the validation TXT record with the authoritative
provider within 48 hours. A checking state is not ownership. See also
[Scaleway's external-domain guide](https://www.scaleway.com/en/docs/network/domains-and-dns/how-to/add-external-domain/).
RegistrarApi `EnableDomainDNSSEC.ds_record` says it is **required for
non-Scaleway nameservers** and **must be omitted for Scaleway nameservers**,
which generate it automatically. Follow this field rule even where an
older external-domain quickstart illustrates sending DS data. With external
registration and Scaleway nameservers, update the DS at that registrar.
`DSRecord` selects exactly one digest or public key. `DSRecord.Digest` may
also contain the public key from which that digest was derived.

**Local safeguards.** Bind `DnsEvidence::Domain` to the observed registrar,
current nameservers, TLD support, DNSSEC, lock and renewal state. Enable
only with confirmed support and a disabled state. Disable only when enabled.
Do not act through Scaleway when it controls neither registrar nor DNS.
Use `coordinate_ds()` for external registration, nondefault delegation,
disable, nameserver replacement and removing an external registration.
It confirms a separately reviewed coordination plan; it never updates a
parent or registry. Confirm publication, propagation and rollback timing
independently. `enabling`/`disabling` acknowledge work in progress.

The request subset is local policy, not a provider algorithm guarantee:
16-bit key tags; `rsasha256`, `rsasha512`, `ecdsap256sha256`,
`ecdsap384sha384`, `ed25519` or `ed448`; `sha_256`/`sha_384` hex digests
of 64/96 digits or Base64 public keys (at most 8,192 encoded bytes; fixed
sizes checked for the elliptic-curve forms). Responses can describe older
algorithms. An explicitly requested record must match supplied DS evidence
when returned. No local key generation, cryptography, trust validation or
implicit DNSSEC disablement. Verify delegation and resulting records with
trusted independent tools.

## Contact and transfer privacy

- RegistrarApi `CreateContact` specifies ISO alpha-2 country and
  `+CC.NationalNumber` phone format. `UpdateContact.country` is not updatable.
  Use uppercase country, an explicit legal form, identity and address, company
  name for corporate contacts, and explicit `whois_opt_in` and `resale`.
  Positive flags require `publish_contact()` and `allow_resale()` respectively.
  Only send the intended PATCH fields. Omit unknowns; do not use null as
  an undocumented clearing instruction. Supply TLD-specific extensions
  deliberately. Check compatibility by intended role and domain/TLD; an
  HTTP success may contain a negative compatibility report.
- Use one ID or one inline contact per role. Changes to owner use
  `TradeDomain`, not deprecated `UpdateDomain` owner fields. The trade's
  typed body uses `project_id`, not the older prose's `organization_id`.
  This client requires an explicit new owner and rejects a different bound
  project; it does not select an arbitrary historical contact.
  `BuyDomains.owner_contact_update` applies upon payment **even if later
  registration fails**. Supply `update_owner_on_payment()` independently.
- `LockDomainTransfer` prevents outgoing transfer and code retrieval.
  `UnlockDomainTransfer` is separate. `GetDomainAuthCode` requires freshly
  confirmed unlocked internal state. A TLD-specific procedural message is
  not a valid code. `TransferInDomain.domains` accepts an optional code per
  domain. Omit the code or owner only with independently verified exceptions
  via `DnsOffer::without_auth_code` or `without_contacts` for each affected
  transfer. Never turn a lock, an error, a wait or a message into an order.
- `RetryInboundTransfer` is a new, paid-risk decision, never an SDK retry.
  Review the failed transfer ID, task ID, domain, account and cause. The
  wire carries the domain and project, **not** both observed IDs. Only
  `err_internal`, `err_transfer_prohibited`, `err_transfer_impossible`,
  `err_invalid_authcode` and `err_domain_too_young` can be reviewed after
  independent resolution; invalid code requires a replacement. Recheck
  status immediately. Pending, duplicate, throttled and unknown observations
  grant nothing.

Treat all targets, emails, addresses, answers, codes, validation TXT values,
tokens, private keys, zone data and task details as confidential. Never log
callbacks or persist raw responses. Keep caller-owned sensitive bytes in a
`cloud_sdk_sanitization::SecretBuffer`, borrow text for the record and review,
drop the plan, request and review before the guard, and erase any copies.
Authorization codes, keys, answers, PINs and provider tokens must use the
same underlying borrow in approved and actual records. SDK buffer cleanup
cannot erase external copies or data already sent.

## Purchases, renewals and recovery

RegistrarApi `SearchAvailableDomains` accepts up to ten search terms.
Omit `tlds` for the provider's popular-TLD selection. As described in the
RegistrarApi quickstart, an unsupported suffix returns `"tld": null`.
For both `available_domains[]` and `exact_match_domain`, reading
`AvailableDomain::TLD` yields `Presence::Null` in this case, distinct from
`Presence::Absent` when omitted. Neither supplies a registration offer.
Populated TLDs still have to match the domain.

Availability, a TLD offer and a returned `operation_path` are observations,
not reservations, approved destinations or guaranteed prices. Check eligibility,
premium terms, taxes, grace/redemption deadlines and the **whole** price
independently.
`ListRenewableDomains` provides the remaining renewal maximum. Use the
intersection with the TLD duration limits. `RenewDomains.force_late_renewal`
authorizes extra fees: select `LateRenew` and quote them explicitly.
Use `recurring()` for purchase with auto-renew or enabling auto-renew.
Review future obligations separately; a local permit cannot cap future
provider invoices.

Example using the neutral `cloud_sdk::operation::CurrencyCode`. All amounts
and terms here are fictional. This example does not purchase anything.

```rust
use cloud_sdk::operation::CurrencyCode;
use cloud_sdk_scaleway::{
    control::{
        ContractError, DnsChange, DnsOffer, DnsReview, Intent,
        domain::v2beta1::registrar::RenewDomains,
        execute::Approval,
    },
    identity::{AccountScope, ProjectId},
};

fn main() -> Result<(), ContractError> {
    let project = ProjectId::new("11111111-1111-4111-8111-111111111111")
        .map_err(|_| ContractError::Scope)?;
    let names = ["example.test"];
    let terms = [DnsOffer::new(names[0], DnsChange::Renew, 2500).years(1, 3)];
    let currency = CurrencyCode::new("EUR").map_err(|_| ContractError::Value)?;
    let expected = RenewDomains::request(&names, 2, false)?;
    let review = DnsReview::new(AccountScope::Project(project), DnsChange::Renew, &expected)
        .priced(&terms, currency, 2, 2500)?;
    let intent = Intent::default().review_dns(&review);
    let request = RenewDomains::request(&names, 2, false)?;
    let cost = review.cost().ok_or(ContractError::Intent)?;
    let approval = Approval::BillableMutation(cost);
    // Construct Decision::Confirm only after fresh state and price checks.
    let _ = (request, intent, approval);
    Ok(())
}
```

`priced` requires 1-100 distinct domain quotes in request order. Each covers
the full requested term in the same currency and scale (0-9 decimal places).
The checked sum of nonzero amounts must not exceed the explicit ceiling.
The independent dispatch decision must match the risk variant, currency,
scale, sum and ceiling exactly. These are conservative ledger classifications,
not claims that every action costs money. In particular disabling auto-renew
and retrying a transfer still require billable-destructive review. Without
a substantiated nonzero charge, stop; do not invent a nominal price.

For buy, renew, transfer and trade, compare the **entire** returned domain
set and account. Use `verify_dns_task` with the retained task ID, then
`DnsReview::dns_task` and `dns_observation` with a fresh workflow selection
for this order. Read `ListTasks` explicitly. No matching task on a page
returns `None`. A changed scope, kind or reported domain cannot complete the
order. `new` and `pending` require bounded observation, `waiting_payment`
requires user input, `error` and unfamiliar states stop, and only `success`
reports task completion. Use a bounded `TaskWaiter` and recheck all affected
domains, contacts, invoices and transfers. No payment or polling is automatic.

Every row uses `Never` retry and `RetryAfterOnly` rate evidence. Respect
checked 429 `Retry-After` without resubmitting. Authorization is single use.
Cancellation, including dropping a reserved future before polling, may mean
`PossiblySent`. Keep the handle and reconcile failed delivery from independent
observations; a partial order is not a failed order. An HTTP success rejected
by the decoder is already checked delivery, not proof of non-application.
Never resubmit because of missing data, a timeout or an unreadable reply.
Recheck state, costs and intent before any new permit.

## Offline verification

The DNS fixtures in
[control/api/tests/dns](../crates/cloud-sdk-scaleway/src/control/api/tests/dns.rs)
compare exact paths, headers, request bytes and checked successes against
independent mocks in blocking, Send-async and local-async modes. Run
`cargo test --locked --offline -p cloud-sdk-scaleway --features control --lib control::api::tests::dns`
and repeat with `--all-features`. No live service or external resolver is
required.
