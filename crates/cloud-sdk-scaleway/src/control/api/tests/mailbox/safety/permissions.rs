use super::*;
use routing::{Snapshot, alias_list, rule_list};

#[test]
fn aliases_and_destinations_cannot_change_parent_or_forward_back_to_the_mailbox() -> Result<()> {
    let source = Snapshot::new()?;
    let routing = source.routing();
    for (part, address, error) in [
        ("other", "other@outside.test", ContractError::Scope),
        ("local", "other@example.test", ContractError::Intent),
        ("SALES", "SALES@example.test", ContractError::Duplicate),
        ("OPS", "OPS@example.test", ContractError::Value),
        (".start", ".start@example.test", ContractError::Value),
    ] {
        rejected(
            &CreateAlias::request(part, BOX)?,
            Change::CreateAlias { routing, address },
            error,
        );
    }
    for (destination, error) in [
        ("first@OUTSIDE.test", ContractError::Duplicate),
        ("ops@example.test", ContractError::Value),
        ("Sales@example.test", ContractError::Duplicate),
        ("name@example.test,other@outside.test", ContractError::Value),
        (
            "name@example.test\r\nCc: other@outside.test",
            ContractError::Value,
        ),
    ] {
        rejected(
            &CreateForwarding::request(BOX, destination)?,
            Change::CreateForwarding {
                routing,
                destination,
            },
            error,
        );
    }
    let destination = "approved@outside.test";
    let add = Change::CreateForwarding {
        routing,
        destination,
    };
    rejected(
        &CreateForwarding::request(BOX, "other@outside.test")?,
        add,
        ContractError::Intent,
    );
    rejected(
        &CreateForwarding::request(OTHER, destination)?,
        add,
        ContractError::Scope,
    );
    rejected(
        &UpdateForwarding::request(OTHER, destination)?,
        Change::UpdateForwarding {
            routing,
            destination,
        },
        ContractError::Scope,
    );
    rejected(
        &DeleteAlias::request(OTHER)?,
        Change::DeleteAlias(routing),
        ContractError::Scope,
    );
    rejected(
        &UpdateAlias::request(ALIAS)?.with(UpdateAlias::DESCRIPTION, "Primary")?,
        Change::UpdateAlias(routing),
        ContractError::Intent,
    );
    let request = CreateForwarding::request(BOX, destination)?;
    let evidence = review(&request, add);
    let reply = forwarding(NEW, "approved", "provisioning");
    for received in [
        reply.replace("approved@", "changed@"),
        reply.replace(BOX, OTHER),
        reply.replace(NEW, RULE),
    ] {
        bad(
            approved(&evidence),
            CreateForwarding::request(BOX, destination)?,
            &received,
            ContractError::Scope,
        );
    }
    Ok(())
}

#[test]
fn copy_policy_must_be_explicit_and_must_not_lose_the_last_route() -> Result<()> {
    let source = Snapshot::new()?;
    let routing = source.routing();
    let request =
        || UpdateMailboxForwarding::request(BOX)?.with(UpdateMailboxForwarding::ENABLED, true);
    let approve = Change::ForwardingPolicy {
        routing,
        enabled: true,
        keep_copy: true,
    };
    rejected(
        &request()?.with(UpdateMailboxForwarding::KEEP_COPY, false)?,
        approve,
        ContractError::Intent,
    );
    rejected(
        &request()?,
        Change::ForwardingPolicy {
            routing,
            enabled: true,
            keep_copy: false,
        },
        ContractError::Intent,
    );
    rejected(
        &UpdateMailboxForwarding::request(BOX)?.with_null(UpdateMailboxForwarding::KEEP_COPY)?,
        approve,
        ContractError::Value,
    );
    let req = request()?;
    let evidence = review(&req, approve);
    bad(
        approved(&evidence),
        request()?,
        &settings(true, false),
        ContractError::Scope,
    );
    let empty = rule_list(&source.mailbox, r#"{"forwardings":[],"total_count":0}"#)?;
    rejected(
        &req,
        Change::ForwardingPolicy {
            routing: MailboxRouting {
                forwardings: &empty,
                ..routing
            },
            enabled: true,
            keep_copy: true,
        },
        ContractError::Intent,
    );
    let active = reviewed!(
        GetMailboxForwarding::request(BOX)?,
        Change::Inspect(&source.mailbox),
        Get,
        &format!("{ROOT}/mailboxes/{BOX}/forwarding"),
        None,
        &settings(true, false)
    );
    let exclusive = MailboxRouting {
        settings: &active,
        ..routing
    };
    rejected(
        &DeleteForwarding::request(RULE)?,
        Change::DeleteForwarding(exclusive),
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn route_creation_requires_complete_ready_inventory_with_capacity() -> Result<()> {
    let source = Snapshot::new()?;
    let routing = source.routing();
    let alias_request = CreateAlias::request("team", BOX)?;
    let address = "team@example.test";
    let changed = private().exchange(
        GetMailbox::request(BOX)?,
        Method::Get,
        &format!("{ROOT}/mailboxes/{BOX}"),
        None,
        &mailbox(BOX, "sales", "ready"),
    );
    rejected(
        &alias_request,
        Change::CreateAlias {
            routing: MailboxRouting {
                mailbox: &changed,
                ..routing
            },
            address,
        },
        ContractError::Value,
    );
    let mut aliases = String::new();
    let mut rules = String::new();
    for (i, id) in [ALIAS, NEW, OTHER, DNS, RULE].into_iter().enumerate() {
        if i != 0 {
            aliases.push(',');
            rules.push(',');
        }
        aliases.push_str(&alias(id, &format!("group{i}"), "ready"));
        rules.push_str(&forwarding(id, &format!("external{i}"), "ready"));
    }
    let full = alias_list(
        &source.mailbox,
        &format!(r#"{{"aliases":[{aliases}],"total_count":5}}"#),
    )?;
    let destinations = rule_list(
        &source.mailbox,
        &format!(r#"{{"forwardings":[{rules}],"total_count":5}}"#),
    )?;
    let capped = MailboxRouting {
        aliases: &full,
        forwardings: &destinations,
        ..routing
    };
    rejected(
        &alias_request,
        Change::CreateAlias {
            routing: capped,
            address,
        },
        ContractError::Limit,
    );
    let destination = "new@outside.test";
    rejected(
        &CreateForwarding::request(BOX, destination)?,
        Change::CreateForwarding {
            routing: capped,
            destination,
        },
        ContractError::Limit,
    );
    for list in [
        page("aliases", &alias(ALIAS, "pending", "provisioning")),
        format!(
            r#"{{"aliases":[{}],"total_count":2}}"#,
            alias(ALIAS, "sales", "ready")
        ),
    ] {
        let partial = alias_list(&source.mailbox, &list)?;
        let change = Change::CreateAlias {
            routing: MailboxRouting {
                aliases: &partial,
                ..routing
            },
            address,
        };
        rejected(&alias_request, change, ContractError::Intent);
    }
    Ok(())
}
