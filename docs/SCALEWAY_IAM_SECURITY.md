# Scaleway IAM policies, credentials and federation

**Pre-GA, global, v1alpha1.** Enable `control`. The 44 operations in this
checkpoint share the versioned `control::iam::v1alpha1::api` module with
[IAM identities](SCALEWAY_IAM.md). The [IAM HTTP reference](https://www.scaleway.com/en/developers/api/iam/)
is the primary contract. `ParseSamlMetadata` is an experimental SDK projection:
it also needs `Intent::experimental()`. A parsed response is not a trusted IdP.

## Review

Use an organization-bound client. Reads require exact resource IDs and the
documented filters. Use `Intent::default().sensitive()` for protected
operations. For each POST, PUT, PATCH or DELETE, additionally call
`iam_security(org, review)` with a fresh `IamSecurity` decision. For policy,
login, alias, security settings and SAML/SCIM changes, and for destructive
credential revocations, then call `iam_recovery(org)`
**only after** testing another independent administrator and recovery route.
Neither intent nor an earlier permission check is authority to dispatch.

For example, replace the rules on a reviewed policy. In production obtain
the decision independently, not by reading back the proposed request:

```rust
# use cloud_sdk::transport::BoundTransport;
# use cloud_sdk_scaleway::control::{ContractError, ControlClient};
# use cloud_sdk_scaleway::identity::{OrganizationId, ResourceId};
# fn replace<'a, T: BoundTransport>(
#     client: &ControlClient<'_, T>, org: OrganizationId<'a>, policy: ResourceId<'a>,
#     reviewed: &[cloud_sdk_scaleway::control::PolicyRule<'_>],
# ) -> Result<(), ContractError> {
use cloud_sdk_scaleway::control::{IamSecurity, Intent};
use cloud_sdk_scaleway::control::iam::v1alpha1::api::{RuleSpecs, SetRules};

let rule = RuleSpecs::object()?
    .with(RuleSpecs::PERMISSION_SET_NAMES, &["IAMReadOnly"])?
    .with(RuleSpecs::ORGANIZATION_ID, org.as_str())?
    .with(RuleSpecs::DENY, false)?;
let rules = [&rule];
let record = SetRules::request(policy.as_str(), &rules)?;
let intent = Intent::default().sensitive()
    .iam_security(org, IamSecurity::ReplaceRules(policy, reviewed))
    .iam_recovery(org);
let prepared = client.prepare(&record, intent)?;
# let _ = prepared;
# Ok(())
# }
```

The independent `PolicyRule` for that example has `permissions:
&["IAMReadOnly"]`, `scope: RuleScope::Organization`, `deny: false` and
`condition: None`. Check the [permission inventory](https://www.scaleway.com/en/docs/iam/policies-permissions/permission-sets/)
for each exact name and compatible scope. A rule for the whole organization
may include future projects. For `RuleScope::Projects`, verify membership in
the organization independently; a UUID does not encode ownership. The SDK
compares the reviewed order and condition exactly and does not interpret
condition expressions. The server evaluates grants and denies.

- Use `PolicyPrincipal::Unassigned` to explicitly detach, not `None` (preserve).
  `ClearRules` alone accepts an empty replacement. Removing a deny can increase
  access. Check effective permissions and affected principals after changes.
  The local profile admits 100 rules, 100 distinct permission sets per rule,
  1,000 project IDs per rule and 4,096 characters per condition.
- `CheckPermissions` requires 1-100 distinct service/name/action checks for
  the selected organization, or the exact selected project on a paired client.
  `ControlResponse<CheckPermissions>::all_allowed()` requires one explicit
  allow per entry. A deny is valid data; an incomplete or unknown decision
  fails decoding. Never substitute this result for IAM authorization.
- Lists of keys, policies and logs require `ORGANIZATION_ID`. Rules require
  `POLICY_ID`, grace periods `USER_ID` and JWTs `AUDIENCE_ID`. Use the actual
  `page()` count and total with the same scope and filters. Quota names,
  finite versus unlimited values and locality identities are checked
  separately; quota observations are not billing or provisioning approval.

## Execution and recovery

Inspect the entire prepared request privately and review a single exact
permit using the [control workflow](SCALEWAY_CONTROL.md). Execute once, in
one mode only. A 404 racing a revocation is not proof this attempt removed
the resource. On cancellation retain the authorized dispatch, inspect
`delivery()`, reread state, then `reconcile` an uncertain attempt using
independent evidence. A checked HTTP response can still fail product checks.
Do not retry or reuse permits. A new action needs new review.

Creating an API key or SCIM token through the [IAM API](https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml)
is a one-time delivery workflow. This does not enable the separate
[SCIM provisioning protocol](SCALEWAY_SCOPE_RESEARCH.md#additional-http-surfaces).
Inspect the protected field without logging it, perform the approved
handoff and drop the response promptly:

```rust
use cloud_sdk_scaleway::control::{ContractError, ControlResponse};
use cloud_sdk_scaleway::control::iam::v1alpha1::api::{CreateScimToken, CreateScimTokenResponse};

fn handoff(
    response: ControlResponse<CreateScimToken>,
    store: impl FnOnce(&str) -> Result<(), ContractError>,
) -> Result<(), ContractError> {
    let token = response.data()?.get(CreateScimTokenResponse::BEARER_TOKEN)?.required()?;
    token.inspect(store)?
}
```

Wire staging is cleared separately from the cleanup-owned decoded value.
The caller is responsible for input storage, callback copies and failures
after dispatch. If delivery is uncertain, inventory and revoke unwanted
credentials before a separately approved replacement. Never use a secret
or a bearer token in an identifier field. This profile requires 20-character
uppercase alphanumeric `SCW` access IDs and UUID JWT identifiers. A key's
default Object Storage project is not a restriction on bearer permissions.
Request a future `KeyLifetime::Expires` with a trusted sample of time or
explicitly accept `ProviderDefault`. [Organization duration limits](https://www.scaleway.com/en/docs/iam/credentials/set-credentials-maximum-duration/)
do not retrofit existing API keys.

## Login and federation

Login-method patches must explicitly leave the reviewed working method
enabled. Review password renewal relaxation and unlimited key lifetime
separately. Conservative local mutation limits are 3-1,000 login attempts
and at least 60 seconds for grace, session and nonzero key durations.
A zero maximum key duration removes the limit and requires matching intent.
These are client boundaries, not claims about server defaults.

For [SAML setup](https://www.scaleway.com/en/docs/iam/user-provisioning/set-up-identity-federation/)
compare the IdP, exact entity ID, HTTPS sign-on URL, certificate purpose,
issuer, validity and trust chain with independent evidence. The SDK never
follows URLs or automates a browser login. Metadata must be a reviewed
UTF-8 SAML metadata envelope, at most 256 KiB, with a simple ASCII `.xml`
filename and XML MIME type. DTDs, markup declarations, private-key markers
and extra processing instructions are outside this profile. The check is
not an XML parser. The SDK sends bytes only to the selected control route.

Certificate input is bounded to 32 KiB of text and 16 KiB decoded, in
base64 or certificate PEM. Only base64 and outer sequence framing are
checked; this is **not** X.509 validation or signature verification. Parsed
metadata must contain 1-32 signing certificates. No metadata result can
authorize a configuration change. Require a separate `IamSecurity` decision
and a tested recovery route before provisioning, changing trust or revoking
the old configuration.

SCIM configuration and token metadata can omit `srn`. If supplied, it must
be a global IAM name: `srn://iam.scw.eu/scim/{id}` for the configuration or
`srn://iam.scw.eu/scim-tokens/{id}` for a token. The UUID must match the
returned object's own `id`, not the organization ID or the token's parent
`scim_id`. An empty, null or mismatched name fails the entire response,
including a token page or the one-time token handoff.

The rendered resource table omits both SCIM forms. Run
`python3 scripts/check_scaleway_srn_patterns.py` offline to exercise the
Rust parser against the locked control schemas directly. It checks one
synthetic example per distinct pattern branch and rejects a foreign
partition for each. This tests the shapes, not every possible identifier
matched by the schemas' wildcards or fields with no pattern.
