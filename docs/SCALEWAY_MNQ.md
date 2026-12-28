# Scaleway Queues and Topics management

Enable `control`. Under `control::mnq::v1beta1`, `console::GetProtocols` is a
documented project status read. The separate `sqs` and `sns` modules each provide
activation, deactivation, service information and five product credential
operations. These are control requests authenticated with `X-Auth-Token`, not
messages. The service filter is part of the operation, never a free-form URL.

## Review a publish-only grant

```rust
use cloud_sdk_scaleway::{
    control::{Intent, MessagingPermissions, MessagingProtocol, MessagingReview,
        mnq::v1beta1::sqs::{CreateSqsCredentials, SqsPermissionsInput}},
    identity::{ProjectId, Region},
};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
let grants = SqsPermissionsInput::object()?
    .with(SqsPermissionsInput::CAN_PUBLISH, true)?
    .with(SqsPermissionsInput::CAN_RECEIVE, false)?
    .with(SqsPermissionsInput::CAN_MANAGE, false)?;
let request = CreateSqsCredentials::request(project.as_str(), &grants)?
    .with(CreateSqsCredentials::NAME, "producer")?;
let decision = MessagingReview::Issue(MessagingPermissions {
    can_publish: true,
    can_receive: false,
    can_manage: false,
});
let intent = Intent::default().sensitive()
    .messaging(project, Region::FrPar, MessagingProtocol::Sqs, decision);
# let _ = (request, intent);
# Ok(()) }
```

Pass this request and intent to the [control client](SCALEWAY_CONTROL_EXECUTION.md).
The project, region and service must match the independent decision. Choose
`Sqs` for Queues and `Sns` for Topics and Events. Creation requires all three
permission bits, including explicit denials. A grant is not proof of current
remote authorization. On a partial update, review the complete resulting rights
including the previously observed values. A conflicting response is an uncertain
change; reconcile via fresh reads and never retry issuance automatically.

## Protect the one-time result

```rust
use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp};
use cloud_sdk_scaleway::{
    control::{ContractError, ControlResponse, MessagingPermissions,
        mnq::v1beta1::sqs::CreateSqsCredentials},
    credentials::{AccessKeyPair, Credentials},
    identity::{ProjectId, Region},
};

fn admit<'a>(
    result: ControlResponse<CreateSqsCredentials>,
    project: ProjectId<'a>,
    scope: &'a mut [u8],
    lifetime: CredentialLifetime,
    now: CredentialTimestamp,
) -> Result<(Credentials<'a, AccessKeyPair>, MessagingPermissions), ContractError> {
    result.into_messaging_credentials(project, Region::FrPar, scope, Some(lifetime), now)
}
```

Store the credential ID separately for revocation. Use an audience buffer of
`cloud_sdk::authentication::MAX_SCOPE_VALUE_BYTES`. Conversion consumes the
checked response even on failure. The resulting [credential owner](SCALEWAY_CREDENTIALS.md)
is bound to the official regional product host, service, audience and project.
It cannot serve as a control-plane token. No returned endpoint is trusted for
dispatch. Enabled service information must match the known HTTPS origin in
Paris or Amsterdam. No follow-up request is automatic.

- Require a matching explicit project filter for credential lists. Treat
  permissions, identifiers, checksums and all responses as sensitive. Never
  log keys or payloads. A secret may only be returned by creation.
- [Revocation](https://www.scaleway.com/en/docs/queues/how-to/manage-credentials/)
  is irreversible on the service. Stop local dispatch and revoke the local owner
  too. Neither action alone removes every external copy. Verify the result by
  observing remote state, particularly after cancellation or uncertain delivery.
- Before deactivation check message retention, subscriptions, dependents and
  charges. Destructive approval is required separately for permission updates,
  revocation and deactivation. Do not equate service activation with free usage.
- Run `cargo test -p cloud-sdk-scaleway --features control --lib tests::mnq`.
  The tests use mock transports only. Entitlements and provider IAM policy are
  not discovered by these checks.
