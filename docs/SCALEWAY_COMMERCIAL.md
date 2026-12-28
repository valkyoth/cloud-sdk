# Scaleway Billing, Partner and Catalogs

Enable `control` (no_std + alloc). Operations live under
`cloud_sdk_scaleway::control`. All 44 use `Locality::Global` on
`api.scaleway.com`, including queries filtered by zone. Use an independently
configured `ControlClient` for the operation's service, version and account.
The [control guide](SCALEWAY_CONTROL.md) describes construction, typed fields,
authorization, dispatch and checked results.

## Capability and execution

Every row supports blocking, Send async and local async. In each module,
use the named operation's `request(...)` and typed fields. The table groups
the [ledger](../provider-drift/scaleway/contracts.jsonl) by exact approval
class. The two catalog families are reads only: no order, launch, reservation,
entitlement check or acceptance of commercial terms is implied by a listing.

| Module | Risk | Operations |
| --- | --- | --- |
| `billing::v2beta1::api` | Read | ListConsumptions, ListDiscounts, ExportInvoices, ListInvoices, GetInvoice, ListDiscountLines, DownloadInvoice, ListInvoiceLines, ListTaxes |
| `billing::v2beta1::api` | Destructive | RedeemCoupon |
| `billing::v2beta1::fin_ops` | Read | ListCharges |
| `billing::v2::api` | Read | ListBudgets, GetBudget |
| `billing::v2::api` | Mutation | CreateBudget, CreateBudgetAlert, CreateBudgetAlertNotification, UpdateBudgetAlert |
| `billing::v2::api` | Destructive | UpdateBudget, UpdateBudgetAlertNotification, DeleteBudget, DeleteBudgetAlert, DeleteBudgetAlertNotification |
| `billing::v2::electronic_billing` | Read | ListElectronicAddresses, GetElectronicAddress |
| `billing::v2::electronic_billing` | Mutation | CreateElectronicAddress |
| `billing::v2::electronic_billing` | Destructive | UpdateElectronicAddress, DeleteElectronicAddress |
| `partner::v1::api` | Read | ListOrganizations, GetOrganization |
| `partner::v1::api` | Mutation | CreateOrganization, UpdateOrganization, RequestAdminRole, UnlockOrganization |
| `partner::v1::api` | Destructive | LockOrganization |
| `marketplace::v2::api` | Read | ListCategories, GetCategory, ListImages, GetImage, ListVersions, GetVersion, ListLocalImages, GetLocalImage |
| `marketplace::v2::console` | Read | ListFullImages |
| `product_catalog::v2alpha1::public_catalog` | Read | ListPublicCatalogProducts |

Use `Intent::default().sensitive()` for protected Billing and Partner
payloads. It does not replace authorization. Before **any** write, check the
exact target, customer relationship, existing state and effects independently.
Use `prepare`, review the exact request privately, then obtain a fresh
[one-attempt permit](SCALEWAY_CONTROL_EXECUTION.md) with the matching risk.
A checked HTTP response can still fail business validation. Reconcile before
another attempt. Do not retry coupon, invitation, subscription or account
changes on the assumption that an error means nothing happened.

## Billing and FinOps

The [Billing](https://www.scaleway.com/en/developers/api/billing/v2beta1/schema.yml)
and [FinOps](https://www.scaleway.com/en/developers/api/billing_finops/v2beta1/schema.yml)
contracts are **v2beta1**, not v2. Use `AccountScope::Organization` with
an explicit matching `organization_id` wherever available. In particular,
omitting the discount selector can include managed customers. This client
rejects that wider query. For reads by invoice ID, supply
`billing_target(org, invoice)` from a trusted organization-specific lookup.
File and discount-line envelopes cannot prove that relationship on their own.

- Consumption takes exactly one of `organization_id` or `project_id`. For a
  project use `Project` or `OrganizationProject` and the matching project
  selector. The latter also checks the returned consumer organization.
  Months use `YYYY-MM`. Compare timestamps as instants, not string order.
- FinOps prose mentions multiple organizations; the locked parameter is
  singular and required. Supply `project_ids` on an organization/project
  destination. Array filters use repeated keys. Charge data is not a
  substitute for the invoice; aggregation and rounding can differ.
- Monetary objects retain exact signed units and nanos. No floating-point
  conversion, default currency or implicit exchange. Negative credits are
  valid; mixed signs, mixed invoice currencies and fractional budget limits
  are not. Optional `invoice_currency(org, code)` pins the expected
  invoice currency. Discount and tax numbers retain their schema-specific
  numeric representation. SDK evidence resolves the tax wrappers to
  nullable JSON numbers, not objects.
- `RedeemCoupon` requires `redeem_coupon(org, code)` **then**
  `accept_commercial_terms()` for the reviewed organization and exact code.
  This POST has query parameters only. Protect targets, traces and proxy
  logs just like a secret body. Do not retry on uncertain delivery.

```rust
use cloud_sdk_scaleway::control::{ContractError, Operation, billing::v2beta1::fin_ops::ListCharges};
use cloud_sdk_scaleway::identity::Locality;

let org = "22222222-2222-4222-8222-222222222222";
let project = "11111111-1111-4111-8111-111111111111";
let projects = [project];
let first = ListCharges::request(org)?
    .with(ListCharges::PROJECT_IDS, &projects)?
    .with(ListCharges::PAGE_SIZE, 25)?;
assert!(ListCharges::route(Locality::Global).is_ok());
assert_eq!(format!("{first:?}"), "Record([redacted])");
# Ok::<(), ContractError>(())
```

## Experimental Billing v2

The public inventory does not supply a Billing v2 HTTP schema. The 16
[reviewed SDK operations](SCALEWAY_SDK_EXPERIMENTAL.md) come from the
[pinned Go SDK](https://github.com/scaleway/scaleway-sdk-go/blob/12bf62aead45535f1a6f537530fa84e81b78a2e5/api/billing/v2/billing_sdk.go)
and corroborating Python declarations. Their status contract is 2xx with
typed JSON, or empty 2xx for deletes. They require `experimental()`;
this is not a promotion to GA or evidence of account eligibility.
The SDK does not supply a second v2 invoice, consumption or coupon route.

- Bind `invoice_currency(org, code)` for budgets, alerts and notifications.
  The positive `u32` limit is in whole invoice units, not cents. Alert
  percentages are positive integers. Alerts do not cap spend. The
  [billing alert guide](https://github.com/scaleway/docs-content/blob/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/billing/finops/use-billing-alerts.mdx)
  describes one shared budget, up to ten alerts, and cascading deletion.
  Use `budget_review(org, budget, current_count)` from a fresh read before
  adding an alert, changing the budget or removing it **and all its alerts**.
  This includes the target check. Do not infer a zero count from an absent
  alert list. An independent review is not an atomic server condition.
- Otherwise use `billing_target(org, id)` for each ID-bearing operation,
  including the parent alert when creating a notification. Verify the
  parent chain and recipient authority separately. Select exactly one
  nonempty, duplicate-free channel: international `+` numbers, email
  addresses or HTTPS webhooks. A webhook can disclose billing information;
  independently approve its destination. The client never connects to it.
- Electronic invoicing requires `electronic_billing(org)` and, for writes,
  `accept_commercial_terms()`. Confirm invoicing eligibility and effective dates
  separately from budget access. An electronic address is a routing value,
  not necessarily an email. Use the same target check for existing addresses.
  An omitted PATCH field is not an instruction to clear it.

```rust
use cloud_sdk::operation::CurrencyCode;
use cloud_sdk_scaleway::control::{ContractError, Intent, billing::v2::api::CreateBudgetAlert};
use cloud_sdk_scaleway::identity::{OrganizationId, ResourceName};

let org = OrganizationId::new("22222222-2222-4222-8222-222222222222")
    .map_err(|_| ContractError::Value)?;
let budget = ResourceName::new("reviewed-budget").map_err(|_| ContractError::Value)?;
let currency = CurrencyCode::new("EUR").map_err(|_| ContractError::Value)?;
let intent = Intent::default().experimental().sensitive()
    .invoice_currency(org, currency)
    .budget_review(org, budget, 2);
let request = CreateBudgetAlert::request(budget.as_str(), 80)?;
# let _ = (intent, request);
# Ok::<(), ContractError>(())
```

## Partner and public catalogs

[Partner v1](https://www.scaleway.com/en/developers/api/partner-api/v1/schema.yml)
is restricted to official partners with applicable permissions
(`ResellerFullAccess`). The historical Reseller service is superseded.
Use `partner_access(partner, None)` with the partner organization for list
and create. The create body must carry that same `partner_id`. For a
specific customer, bind the destination to the managed **customer**
organization and use `partner_access(partner, Some(customer))`. The two
identities must differ. Verify the relationship outside this client.

After calling `partner_access`, all Partner writes also require `accept_commercial_terms()`. Review access grants,
lock impact, eligibility to unlock, and customer ID changes affecting future
invoices. Lock and unlock send `{}`. The
[Partner SDK request](https://github.com/scaleway/scaleway-sdk-go/blob/12bf62aead45535f1a6f537530fa84e81b78a2e5/api/partner/v1/partner_sdk.go)
and both schema examples supply username, email and password on
`RequestAdminRole`. The constructor requires all three despite missing
schema flags. Protect the caller's buffers and expect empty HTTP 204.
Other documented commercial JSON successes use HTTP 200.

Use `AccountScope::Unscoped` for [Marketplace v2](https://www.scaleway.com/en/developers/api/marketplace/v2/schema.yml),
its [console listing](https://www.scaleway.com/en/developers/api/marketplace/console/v2/schema.yml)
and [Product Catalog v2alpha1](https://www.scaleway.com/en/developers/api/product-catalog/public-catalog/v2alpha1/schema.yml).
The public catalog advertises anonymous access; these bindings still use
the ledger's authenticated control transport. Unscoped is not a wildcard.
Select one image ID, version ID or label for local images. The console
listing requires at least one local image satisfying all requested machine
filters. Catalog locality filters are mutually exclusive. API IDs match
the product-specific offer or server type, not a SKU. Check status and
availability again before acting elsewhere.

## Pagination and files

Use the [bounded pager](SCALEWAY_PAGINATION.md) with stable scope and
filters. Page numbers start at one. Use at most 100 results per page,
or 1,000 for invoice and discount lines. FinOps uses opaque `page_token`
instead of a page number; missing, null or empty next tokens are terminal.
Never follow returned links. Keep tokens out of logs. Commercial input
strings are limited to 4,096 bytes and repeated selectors or recipients
to 100 entries per field.

Invoice download (PDF) and export (CSV) return a JSON `File`, not an
HTTP redirect or a raw stream. Inspect `File::CONTENT` as validated
nonempty Base64. Export accepts page controls but a file has no row
count or automatic continuation. Require a matching content type and
a single display name of at most 255 bytes. Do not use the name as a path,
execute the contents or trust the media declaration as a file parser.
The response must fit caller storage and the 8 MiB control limit; the
protected JSON reader caps each string at 1 MiB, at most 768 KiB of decoded
file data. A limit error is not a partial file.

The pinned source inventory is documentation build `v1.9503.0`.
Run `cargo test -p cloud-sdk-scaleway --features control --lib control::api::tests::commercial`
for offline fixtures. No operation in these examples performs a request.
