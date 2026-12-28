# Scaleway Mailbox management (C63)

Enable `control` and import the operation markers from
`cloud_sdk_scaleway::control::mailbox::v1alpha1::api`. The 24 public
operations in the [Scaleway Mailbox schema](https://www.scaleway.com/en/developers/api/mailbox/v1alpha1/schema.yml)
are global, at `api.scaleway.com/mailbox/v1alpha1`. The reviewed source
SHA-256 is `30eacbbb90362bee1134ca1c03d6753189ae725a929f7655ba7e2b803530f684`.
This is the public alpha-versioned API of a beta product, not an SDK-only
fallback. Availability and project permissions must be checked independently.

Only management metadata and administrative changes are covered. No sign-in
to a mailbox, message, folder, attachment, webmail, mail client, SMTP, POP3,
IMAP or DNS client is provided. Returned service URLs and record values
are **untrusted metadata**, never transport destinations or authorization.

## Operation map

Paths are relative to `/mailbox/v1alpha1`. `:d`, `:m`, `:a` and `:f` denote
domain, mailbox, alias and forwarding UUIDs. GET and DELETE have **no**
body. Every other request has an explicit JSON body, including `{}` for
the two action POSTs. Unless noted the only success is **200 JSON**; even
a DELETE returns the affected object. The last column names the required
`MailboxChange` variant. Dashed entries need no product approval.

| Marker | Method and path | Body fields | Risk | Review |
|---|---|---|---|---|
| ListDomains | GET /domains | - | R | - |
| GetDomain | GET /domains/:d | - | R | - |
| CreateDomain | POST /domains | project_id, name | B | RegisterDomain |
| DeleteDomain | DELETE /domains/:d | - | D | DeleteDomain |
| GetDomainRecords | GET /domains/:d/records | - | R | DomainRecords |
| ValidateDomainRecords | POST /domains/:d/validate-records | `{}`; **204 empty** | M | ValidateDomain |
| ListMailboxes | GET /mailboxes | - | R | - |
| GetMailbox | GET /mailboxes/:m | - | R | - |
| BatchCreateMailboxes | POST /batch-create-mailboxes | mailboxes, domain_id, subscription_period | B | Provision |
| UpdateMailbox | PATCH /mailboxes/:m | subscription_period and/or new_password | BD | UpdateMailbox |
| DeleteMailbox | DELETE /mailboxes/:m | - | D | DeleteMailbox |
| RestoreMailbox | POST /mailboxes/:m/restore | `{}` | BD | RestoreMailbox |
| ListAliases | GET /aliases | - | R | Inventory |
| GetAlias | GET /aliases/:a | - | R | Inspect |
| CreateAlias | POST /aliases | local_part, mailbox_id, optional description | M | CreateAlias |
| UpdateAlias | PATCH /aliases/:a | description | M | UpdateAlias |
| DeleteAlias | DELETE /aliases/:a | - | D | DeleteAlias |
| ListForwardings | GET /forwardings | - | R | Inventory |
| GetForwarding | GET /forwardings/:f | - | R | Inspect |
| CreateForwarding | POST /forwardings | mailbox_id, email | M | CreateForwarding |
| UpdateForwarding | PATCH /forwardings/:f | email | D | UpdateForwarding |
| DeleteForwarding | DELETE /forwardings/:f | - | D | DeleteForwarding |
| GetMailboxForwarding | GET /mailboxes/:m/forwarding | - | R | Inspect |
| UpdateMailboxForwarding | PATCH /mailboxes/:m/forwarding | keep_copy and/or enabled | D | ForwardingPolicy |

R means Read, M Mutation, B BillableMutation, D Destructive and BD
BillableDestructive. These are review classes, not pricing statements.
`Intent::sensitive()` is mandatory on all mailbox, alias and forwarding
operations and on GetDomainRecords. Treat all outputs as private, including
the other domain operations. A DNS validation token is sensitive.

## Preparing a request

Start with the generated `request` constructor and use `with` for typed
optional fields. Read the correct parent first. Bind the independent
decision to the account, operation and exact record using `MailboxReview`.
The setter replaces, rather than combines with, any earlier product
approval. It cannot grant IAM authority, satisfy a C13 decision or make
an observation fresh. For example, given a recently checked mailbox:

```rust
use cloud_sdk_scaleway::{
    control::{
        ContractError, ControlResponse, Intent, MailboxChange, MailboxReview, MailboxTerm,
        mailbox::v1alpha1::api::{GetMailbox, UpdateMailbox},
    },
    identity::AccountScope,
};

fn review_renewal(
    account: AccountScope<'_>,
    id: &str,
    before: &ControlResponse<GetMailbox>,
) -> Result<(), ContractError> {
    let patch = UpdateMailbox::request(id)?
        .with(UpdateMailbox::SUBSCRIPTION_PERIOD, "yearly")?;
    let evidence = MailboxReview::new(account, &patch, MailboxChange::UpdateMailbox {
        mailbox: before,
        renewal: Some(MailboxTerm::Yearly),
        replace_password: false,
    });
    let intent = Intent::default().sensitive().mailbox(&evidence);
    // Use client.prepare(&patch, intent) on the trusted global control client.
    let _ = intent;
    Ok(())
}
```

Project-bound clients must supply their own `project_id` on every list.
Only ListDomains, ListMailboxes and ListForwardings allow an organization
client without a project. ListForwardings requires exactly one of
`organization_id` and `project_id`. Use an organization-plus-project
account when both IDs are known. Check independent ownership before using
an opaque ID: where a path has no project segment, the SDK cannot prove the
remote owner until a response arrives. Every returned domain and account
must match all bound scope components. An alias, forwarding or policy
must match an approved parent; a returned child ID alone is insufficient.

## Scope and preconditions

- The four lists use one-based `page` and bounded `page_size` (100,
  or 1000 for mailboxes). The SDK checks body `total_count`, returned
  count, explicit offsets, duplicate IDs and requested status, domain or
  parent filters. Supply the same account, order and selection on every
  page. No pagination or redirect URL is followed. Search is opaque
  provider matching, not identity or ownership evidence.
- For child listings pass `Inventory` with the reviewed GetMailbox
  responses for all eligible parents (one for a mailbox filter, at most
  1024 overall). For child reads pass `Inspect` with the particular parent.
  No fallback to a different project or mailbox is allowed.
- For routing changes and account deletion assemble `MailboxRouting`
  from GetMailbox, GetMailboxForwarding, and **complete** ListAliases
  and ListForwardings for that exact mailbox. For provisioning use the
  complete ListMailboxes for the project. These must be fresh single
  pages with `total_count` equal to the returned count. Do not use status,
  search or domain filters, or an arbitrary last page. The shared response
  retains counts and rows, not query provenance; the caller must verify
  the original filters, scope of empty pages, freshness, concurrency and
  independent authorization before confirming `RemoteState::Satisfied`.
- Record IDs are non-nil UUIDs. Timestamps are checked when present, as
  are owner identities, field shapes and known statuses. A reply with
  unknown object members, including an unexpected credential field, is
  rejected before returning a typed view. No unknown status grants
  authority. Counts, dates, states or identity echoes that are essential
  to a particular change cannot be inferred from absent data.

## Lifecycle

**Domains.** Register only an independently controlled name. Read the
domain before requesting its DNS records. Returned record IDs must be
unique; the domain ID, bounded DNS owner, type, status, level and value
are checked. Only a required TXT `domain_validation` record for the
reviewed zone, not one still validating, can support a validation request
from `waiting_validation` or `validation_failed`. Verify the record and
place it out of band. A 204 acknowledges the request; re-read the domain
until it is `ready` before provisioning. Delete only a checked, empty
domain after reviewing DNS and service dependencies.

**Provisioning.** Supply an explicit monthly or yearly commitment,
reviewed domain, whole-project inventory, and all other occupied local
parts in the zone (including aliases, up to 1024). Every nested
`BatchCreateMailboxesRequestMailboxParameters::object()` must have both
`LOCAL_PART` and `PASSWORD`. No duplicate or reserved local parts or
implicit billing defaults. The domain mailbox count must agree with the
inventory. A success must account for the entire batch by address and
domain, independent of order, with distinct new IDs and the reviewed term.
Missing items or an error do not imply that no accounts were created.

The default [Mailbox product limits](https://www.scaleway.com/en/docs/mailbox/reference-content/mailbox-capabilities-and-limits/)
are applied conservatively: 20 accounts per project, five aliases and five
forwarding destinations per mailbox. Support-granted increases are not
assumed. This client uses a restricted ASCII address profile: letters,
digits, dot, underscore, plus and hyphen in a nonempty local part (64 bytes,
no empty dot segment), DNS labels of 1-63 bytes, 253-byte host and
254-byte whole address. Local collision checks ignore ASCII case.
This is not a general Internet address parser.

**Renewal and access.** Update a ready account with a new commitment,
a password replacement, or explicitly both. A password-only update must
preserve both effective terms. Renewal and cancellation are checked
against the next commitment when present; [subscription changes](https://www.scaleway.com/en/docs/mailbox/how-to/manage-mailbox-subscription/)
can be deferred to the next period. Cancellation is a distinct, explicit
`MailboxTerm::Canceled`, not deletion. Check the returned state and a fresh
observation. Payment, renewal and provisioning states are not completion.
Deletion requires reviewing the whole routing inventory, content loss,
retention and continuity. Expect `deleting` or `deletion_scheduled`.
Only restore a `deletion_scheduled` account with a trusted review time
before `deletion_scheduled_at` and no earlier than known audit timestamps.
A restoring account is not proof of recovered access or contents.

**Aliases and forwarding.** Review all recipients and the local-copy
policy even if forwarding is disabled. A new alias must have the reviewed
full address on the same domain. Alias updates change only the description
(up to 1024 bytes); explicit JSON null clears it. An added or replaced
destination must exactly equal the approved address. Self-delivery,
collisions with existing aliases or destinations and unstable routes
cannot authorize changes. Check other accounts, external aliases,
downstream loops and disclosure authority independently. Review both
resulting policy booleans even for a partial PATCH. Omission retains
the existing boolean; null is not false. Enabling requires a recipient.
Do not remove the last destination when enabled without a local copy.

## Privacy and delivery

The request borrows password storage. Use a caller-owned zeroing buffer
such as `cloud_sdk_sanitization::SecretBuffer`, keep it alive through the
call, then drop it and clear any other copies. C63 binds storage identity
even inside nested records; it never compares password contents for
approval. Passwords must be nonblank, control-free and at most 1024
bytes; this local bound does not replace provider password policy.
Null never authorizes a password reset. The SDK cannot erase the caller's
original input. Keep records, observed text, prepared body inspection,
DNS values, recipients and credentials out of logs and durable traces.

Use the same trusted client to prepare, review and authorize before
`execute_blocking`, `execute_async` or `execute_local_async`. Mutations
require fresh remote checks, matching risk, explicit applicable costs
and a valid single-use permit. The bounded control transport (8 MiB
response ceiling) and schema validation precede the product checks.
A checked HTTP response can still fail decoding. No action has automatic
retry authority. After cancellation, timeout, malformed success, partial
provisioning or uncertain delivery, reconcile with independent current
state before any new decision. Never test a password via mailbox login
to resolve ambiguity. A lost rotation result cannot be proven from
GetMailbox; escalate through the authorized recovery process.

Offline evidence: run
`cargo test -p cloud-sdk-scaleway --features control,std --lib -- control::api::tests::mailbox --nocapture`.
The fixture harness asserts independent method, path, query, body, status
and response expectations for all 24 operations in all three modes.
No live service, real address, token or account credential is needed.
