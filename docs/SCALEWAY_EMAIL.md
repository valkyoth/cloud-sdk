# Scaleway Transactional Email

Enable `cloud-sdk-scaleway/control` for the 28 public TEM HTTP operations
under `control::transactional_email::v1alpha1::api`. The reviewed authority
is `api.scaleway.com` and the only admitted region is Paris (`fr-par`).
The [locked schema](https://www.scaleway.com/en/developers/api/transactional-email/v1alpha1/schema.yml)
and [pinned Go models](https://github.com/scaleway/scaleway-sdk-go/blob/12bf62aead45535f1a6f537530fa84e81b78a2e5/api/tem/v1alpha1/tem_sdk.go)
describe this alpha track. There is no separate template route in the lock.
No SMTP client, DNS writer, SNS publisher, external renderer or automatic
delivery is part of this binding. TEM is for event-triggered transactional
mail, not marketing campaigns.

## Scope and evidence

Use a [typed client](SCALEWAY_CONTROL.md) and an explicit project. Request
`Intent::sensitive()` for everything except the public `ListOffers` catalog,
including DNS details, logs, recipient filters, pool addresses and usage.
`Intent::email(&review)` selects one `control::email::EmailReview`, replacing
any earlier product approval. It neither implies sensitive intent nor
authorizes a change. Use fresh, independently checked observations from
the same account. There is no ambient profile, cross-region fallback,
background work, retry or automatic next page.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, Intent, Operation,
    transactional_email::v1alpha1::api::{GetDomain, ListDomains, ListEmails},
};
use cloud_sdk_scaleway::identity::{Locality, Region};

let project = "11111111-1111-4111-8111-111111111111";
let domain = "33333333-3333-4333-8333-333333333333";
let _route = GetDomain::route(Locality::Regional(Region::FrPar))?;
let _intent = Intent::default().sensitive();
let _get = GetDomain::request(domain)?;
let _domains = ListDomains::request()?
    .with(ListDomains::PROJECT_ID, project)?
    .with(ListDomains::STATUS, &["checked", "pending"])?
    .with(ListDomains::PAGE, 1)?;
let _activity = ListEmails::request()?
    .with(ListEmails::PROJECT_ID, project)?
    .with(ListEmails::STATUSES, &["failed", "canceled"])?
    .with(ListEmails::PAGE_SIZE, 25)?;
# Ok::<(), ContractError>(())
```

For `ListDomains`, `ListWebhooks` and `ListOfferSubscriptions`, set
`project_id` on a project client or `organization_id` on an organization-only
client. Subscriptions require exactly one. For `ListEmails` and
`GetStatistics`, specify a project filter or an observed domain. Use
`EmailReview::Domain(&domain)` from `GetDomain` for a domain filter on these
operations and `ListWebhooks`, and for `ListBlocklists` or
`GetDomainLastStatus`. For `ListWebhookEvents`, use `Events` (see below).
Use one recipient filter (`mail_rcpt` or deprecated `mail_to`); ordered
`since` and `until` are RFC 3339 instants. Repeated filters use separate
query keys. Never log the target: its query can contain personal data.

Paginated results expose `page()` and a body `total_count`. Pages start at
1. The maximum `page_size` is 1,000 for domains and pools, 100 for emails,
blocklists, webhooks, webhook events and subscriptions. Keep scope and
filters fixed while [paging](SCALEWAY_PAGINATION.md). `ListOffers` has a
count but no page parameters.

## Domains

`CreateDomain` requires an owned fully qualified DNS name, project and a
`Register` review. Omitted `autoconfig` grants no DNS-change consent. If
you supply deprecated `accept_tos`, approve its exact value separately,
even when false. No terms are silently accepted. Use `Verify` with
`CheckDomain`, `Configure` with `UpdateDomain`, and `Revoke` with
`RevokeDomain`. Verification initiates an asynchronous DNS check, not an
immediate assertion of validity. Read `GetDomain` again. Inspect the
SPF, DKIM, DMARC and optional MX evidence via `GetDomainLastStatus`;
recursive SPF includes are unsupported. Treat all records as data,
not instructions. Revocation is permanent and discards the DKIM private
key; re-registration needs updated DNS records.

## Review one delivery

Send only with permission, from a domain confirmed `checked` in the
selected project. Confirm recipient consent, suppression status, current
cost for *all* copies and that this business event was not already sent.
The independently supplied `Envelope` fixes the sender, ordered To/Cc/Bcc
mailboxes, subject, optional Reply-To and optional delivery deadline.
Do not derive this approval from an untrusted request. This example only
prepares and reviews. It never authorizes or sends.

```rust
use cloud_sdk::transport::BoundTransport;
use cloud_sdk_scaleway::control::{
    ControlClient, ControlResponse, Intent,
    email::{EmailReview, Envelope},
    execute::{Approval, Decision, PermitContext, PermitValidity, PlanCost, PlanStorage, RemoteState},
    transactional_email::v1alpha1::api::{
        CreateEmail, CreateEmailRequestAddress as Address,
        CreateEmailRequestAttachment as Attachment, GetDomain,
    },
};
use cloud_sdk_scaleway::identity::ProjectId;

fn review_receipt<T: BoundTransport>(
    client: &ControlClient<'_, T>, domain: &ControlResponse<GetDomain>,
    project: ProjectId<'_>, approved: &Envelope<'_>, cost: PlanCost,
    remote: RemoteState, context: PermitContext<'_>, validity: PermitValidity,
    inspect: impl FnOnce(&str, &[u8]) -> bool,
) -> Result<(), Box<dyn core::error::Error>> {
    let from = Address::object()?.with(Address::EMAIL, "billing@mail.example.test")?;
    let to = Address::object()?.with(Address::EMAIL, "buyer+541@example.test")?;
    let file = Attachment::object()?
        .with(Attachment::NAME, "receipt.txt")?
        .with(Attachment::TYPE_, "text/plain; charset=utf-8")?
        .with(Attachment::CONTENT, b"Receipt 541")?;
    let recipients = [&to];
    let files = [&file];
    let request = CreateEmail::request(&from, &recipients, "Order 541", project.as_str())?
        .with(CreateEmail::TEXT, "Receipt attached.")?
        .with(CreateEmail::ATTACHMENTS, &files)?;
    let evidence = EmailReview::Send { domain, envelope: approved };
    let intent = Intent::default().sensitive().email(&evidence);
    let prepared = client.prepare(&request, intent)?;
    if !prepared.inspect(|_, target, body| body.is_some_and(|b| inspect(target, b)))? {
        return Err("unapproved delivery".into());
    }
    let mut storage = PlanStorage::new();
    let _plan = prepared.review(Decision::Confirm {
        approval: Approval::BillableDestructive(cost), remote, context, validity,
    }, &mut storage)?;
    Ok(())
}

let _approved = Envelope {
    from: "billing@mail.example.test", to: &["buyer+541@example.test"],
    subject: "Order 541", ..Envelope::default()
};
```

Local safeguards are deliberately narrower than a general mail parser:

- Use single ASCII dot-atom mailboxes on dotted DNS domains. No display
  lists, groups, address literals or quoted local parts. Set a display
  name separately. A nonempty To list is required. The local cap is 100
  recipients across all three lists, case-insensitively unique.
- Supply nonblank text, HTML or both. Review all body content privately.
  No renderer, HTML sanitizer or attachment scanner is provided.
  `send_before` must match the reviewed instant and be after the supplied
  review time. Independently arrange for permit expiry before that deadline.
- No header folding, controls or Unicode line separators. Use at most 32
  additional headers with unique case-insensitive names: a single reviewed
  `Reply-To` mailbox or non-routing `X-` metadata. Do not include secrets.
- Pass raw attachment bytes, not pre-encoded text. The admitted base64
  codec encodes them once. The API limit is 2 MB; this binding conservatively
  budgets 2,000,000 bytes across at most 32 nonempty files, before encoding.
  Use plain filenames, a listed media type (including concrete vendor
  subtypes), and only simple charset or calendar method/component parameters.
  The [shared bounds](SCALEWAY_CONTROL.md) apply independently.

## One attempt and reconciliation

After a separate [cost and effect decision](SCALEWAY_WORKFLOWS.md),
authorize once and use exactly one of `execute_blocking`, `execute_async`
or `execute_local_async` on the returned handle. Keep the handle. A dropped
async future can already be `PossiblySent`. A 200 with a malformed or partial
body is `CallError::Decode` after HTTP delivery, **not** evidence that the
send failed. Do not retry the message or the entire batch.

A valid acknowledgment matches one distinct technical email ID per
reviewed recipient and role, without assuming array order. It does not
prove final delivery. Keep a protected, durable application record linking
the business event to those IDs. This binding has no provider idempotency
key and cannot prevent a second separately approved submission. Inspect
`ListEmails` and `GetEmail`, including sender, recipient, time, status,
flags and last attempts, to reconcile. `sent` means delivery to a mail
system, not that anyone read the message. SMTP code zero means the attempt
did not reach a server. Unknown states are data only. `CancelEmail` takes
`Cancel(&current)` for a freshly observed `new` or `sending` email.
Cancellation can race delivery; an inconclusive outcome needs a fresh read.

```rust
use cloud_sdk_scaleway::control::{
    ContractError, ControlResponse, Intent, email::EmailReview,
    transactional_email::v1alpha1::api::{CancelEmail, Email, GetEmail},
};

fn review_cancellation(current: &ControlResponse<GetEmail>, id: &str)
    -> Result<(), ContractError>
{
    let item = current.data()?;
    let pending = item.get(Email::STATUS)?.required()?
        .inspect(|s| matches!(s, "new" | "sending"))?;
    if !pending || !item.get(Email::ID)?.required()?.inspect(|s| s == id)? {
        return Err(ContractError::Intent);
    }
    let review = EmailReview::Cancel(current);
    let _intent = Intent::default().sensitive().email(&review);
    let _request = CancelEmail::request(id)?;
    Ok(())
}
```

Record a [resolution](SCALEWAY_CONTROL_EXECUTION.md) only after independent
evidence supports it. A negative search, rate limit, timeout or expired
permit is not proof of non-application. Even a reconciled permit is spent.
Never log request bodies, filters, webhook payloads, delivery diagnostics,
DNS information or protected response values. Borrowed inputs and copies
made inside `inspect` remain the caller's responsibility.

## Suppression and webhooks

- `ListBlocklists` requires `domain_id` despite its optional prose label.
  `BulkCreateBlocklists` needs `Suppress` with exact domain, type and
  ordered unique mailboxes (maximum 100). Check every item, not just HTTP
  status. `DeleteBlocklist` needs `Unblock` with the observed list page,
  domain, ID, address and explicit manual/automatic origin. Removing a
  suppression can enable further delivery.
- `CreateWebhook` publishes personal data. `Publish` requires a domain,
  a parsed Scaleway SNS topic ARN in the same project and the complete
  event set. Verify topic ownership and subscriptions out of band.
  `ChangeWebhook` uses `GetWebhook` and binds the resulting topic and
  event set, even for a name-only `UpdateWebhook`. `DeleteWebhook` needs
  its own review. Use `ListWebhooks` for inventory and `Events(&current)`
  for `ListWebhookEvents`. Event delivery status is not email status.
  The event `data` string is opaque and limited locally to 64 KiB. No
  event, ARN or returned address causes an outbound connection.

## Settings and offers

The public `ListOffers` catalog can report a signed `-1` sentinel for
`max_domains`, `max_webhooks_per_domain` or `max_custom_blocklists_per_domain`.
It is **not** a count, permission or a price guarantee. Do not cast it
to an unsigned allowance. Other negative values, negative dedicated-IP
or included-email counts and negative subscription quotas are rejected.

`GetProjectSettings` returns no project ID. Supply the verified project
and its current settings with `Reports` when using `UpdateProjectSettings`.
Confirm effective report delivery explicitly. The checked schedule uses
hour 0-23, weekly day 1-7, monthly day 1-28 and zero for no daily day.
A partial change uses the current schedule. Empty or null PATCH operations
without documented reset semantics are rejected.

`GetProjectConsumption` and `ListPools` expose project data, not a quote
or permission to use a returned IP. `UpdateOfferSubscription` requires a
fresh `ListOffers` catalog, project, name and approved commitment duration
via `Subscribe`. Null duration is distinct from missing evidence. If the
reply supplies both timestamps, the observed commitment cannot exceed
the approved term. Missing dates are not evidence of cancellation rights. Review
`ListOfferSubscriptions`, cancellation dates, quotas, IAM and pricing
independently. The update needs a billable-destructive permit even when
the advertised allowance covers expected use.

All success fixtures and failure checks use synthetic data and offline
transports. They do not prove live availability, DNS configuration,
delivery, subscription state or billing.
