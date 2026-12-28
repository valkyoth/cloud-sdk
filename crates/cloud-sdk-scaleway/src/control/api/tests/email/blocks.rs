use super::*;

fn entry(id: &str, email: &str) -> String {
    format!(
        r#"{{"id":"{id}","domain_id":"{DOMAIN}","email":"{email}","type":"mailbox_full","reason":"requested","custom":true,"ends_at":null}}"#
    )
}

#[test]
fn suppress_exact_audience_with_per_item_confirmation() -> Result<()> {
    let source = read_domain("checked")?;
    let evidence = EmailReview::Suppress {
        domain: &source,
        emails: &[TO, CC],
        kind: "mailbox_full",
    };
    let case = approved(&evidence);
    let req = BulkCreateBlocklists::request(DOMAIN, &[TO, CC], "mailbox_full")?
        .with(BulkCreateBlocklists::REASON, "requested")?;
    cx().rejects(&req, ContractError::Intent);
    case.rejects(
        &BulkCreateBlocklists::request(OTHER, &[TO, CC], "mailbox_full")?,
        ContractError::Scope,
    );
    case.rejects(
        &BulkCreateBlocklists::request(DOMAIN, &[TO, CC], "mailbox_not_found")?,
        ContractError::Intent,
    );
    case.rejects(
        &BulkCreateBlocklists::request(DOMAIN, &[TO, BCC], "mailbox_full")?,
        ContractError::Intent,
    );
    case.rejects(
        &BulkCreateBlocklists::request(DOMAIN, &[], "mailbox_full")?,
        ContractError::Limit,
    );
    let duplicate = EmailReview::Suppress {
        domain: &source,
        emails: &[TO, TO],
        kind: "mailbox_full",
    };
    approved(&duplicate).rejects(
        &BulkCreateBlocklists::request(DOMAIN, &[TO, TO], "mailbox_full")?,
        ContractError::Duplicate,
    );
    let invalid = "a@example.test, b@example.test";
    approved(&EmailReview::Suppress {
        domain: &source,
        emails: &[invalid],
        kind: "mailbox_full",
    })
    .rejects(
        &BulkCreateBlocklists::request(DOMAIN, &[invalid], "mailbox_full")?,
        ContractError::Value,
    );
    let url = format!("{BASE}/blocklists");
    let payload = format!(
        r#"{{"domain_id":"{DOMAIN}","emails":["{TO}","{CC}"],"type":"mailbox_full","reason":"requested"}}"#
    );
    let reply = format!(
        r#"{{"blocklists":[{},{}]}}"#,
        entry(OTHER, CC),
        entry(BLOCK, TO)
    );
    for invalid in [
        reply.replace(BLOCK, OTHER),
        reply.replace(CC, TO),
        reply.replace(DOMAIN, OTHER),
        reply.replace("true", "false"),
        reply.replace(CC, BCC),
        format!(r#"{{"blocklists":[{}]}}"#, entry(BLOCK, TO)),
    ] {
        rejected(case, &req, Method::Post, &url, Some(&payload), &invalid)?;
    }
    let _ = case.exchange(req, Method::Post, &url, Some(&payload), &reply);
    Ok(())
}

#[test]
fn lifting_suppression_requires_an_observed_entry_in_the_same_domain() -> Result<()> {
    let source = read_domain("checked")?;
    let evidence = EmailReview::Domain(&source);
    let list = ListBlocklists::request(DOMAIN)?
        .with(ListBlocklists::ORDER_BY, "created_at_desc")?
        .with(ListBlocklists::PAGE_SIZE, 50)?
        .with(ListBlocklists::EMAIL, TO)?
        .with(ListBlocklists::TYPE_, "mailbox_full")?
        .with(ListBlocklists::CUSTOM, true)?;
    let path = format!(
        "{BASE}/blocklists?order_by=created_at_desc&page_size=50&domain_id={DOMAIN}&email=buyer%2B541%40example.test&type=mailbox_full&custom=true"
    );
    let reply = format!(
        r#"{{"total_count":"1","blocklists":[{}]}}"#,
        entry(BLOCK, TO)
    );
    cx().rejects(&list, ContractError::Intent);
    for bad in [
        reply.replace("true", "false"),
        reply.replace(TO, CC),
        reply.replace("mailbox_full", "mailbox_not_found"),
    ] {
        rejected(approved(&evidence), &list, Method::Get, &path, None, &bad)?;
    }
    let page = approved(&evidence).exchange(list, Method::Get, &path, None, &reply);
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let removal = |email, custom| EmailReview::Unblock {
        domain: &source,
        page: &page,
        id: ok(ResourceId::new(BLOCK)),
        email,
        custom,
    };
    let req = DeleteBlocklist::request(BLOCK)?;
    approved(&evidence).rejects(&req, ContractError::Intent);
    approved(&removal(TO, false)).rejects(&req, ContractError::Intent);
    approved(&removal(CC, true)).rejects(&req, ContractError::Scope);
    approved(&removal(TO, true)).rejects(&DeleteBlocklist::request(OTHER)?, ContractError::Scope);
    let _ = approved(&removal(TO, true)).exchange(
        req,
        Method::Delete,
        &format!("{BASE}/blocklists/{BLOCK}"),
        None,
        "",
    );
    Ok(())
}
