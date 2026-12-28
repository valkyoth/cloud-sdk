use super::*;

fn rejected<O: Operation>(request: &Record<'_, O>, change: Change<'_>, error: ContractError) {
    let decision = review(request, change);
    approved(&decision).rejects(request, error);
}

mod credentials;
mod lifecycle;
mod permissions;
mod scope;

#[test]
fn sensitive_access_and_replaced_approvals_fail_locally() -> Result<()> {
    let read = GetMailbox::request(BOX)?;
    public().rejects(&read, ContractError::Intent);
    let delete = DeleteMailbox::request(BOX)?;
    private().rejects(&delete, ContractError::Intent);
    let source = routing::Snapshot::new()?;
    let evidence = review(&delete, Change::DeleteMailbox(source.routing()));
    let replaced = Intent::default()
        .sensitive()
        .mailbox(&evidence)
        .accept_contract();
    Case {
        intent: replaced,
        ..public()
    }
    .rejects(&delete, ContractError::Intent);
    let other = DeleteMailbox::request(OTHER)?;
    approved(&evidence).rejects(&other, ContractError::Intent);
    let wrong = review(&other, Change::DeleteMailbox(source.routing()));
    approved(&wrong).rejects(&other, ContractError::Scope);
    const { assert!(!DeleteMailbox::EXPERIMENTAL) }
    let alternate = MailboxReview::new(org(), &delete, Change::DeleteMailbox(source.routing()));
    approved(&alternate).rejects(&delete, ContractError::Intent);
    approved(&MailboxReview::default()).rejects(&delete, ContractError::Intent);
    approved(&evidence).rejects(&RestoreMailbox::request(BOX)?, ContractError::Intent);
    Case {
        intent: Intent::default().mailbox(&evidence),
        ..public()
    }
    .rejects(&delete, ContractError::Intent);
    Ok(())
}
