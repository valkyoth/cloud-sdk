use super::*;

#[test]
fn reviewed_audience_html_headers_deadline_and_bytes_are_exact() -> Result<()> {
    let source = read_domain("checked")?;
    let from = address(FROM)?.with(Address::NAME, "Billing")?;
    let to = address(TO)?.with_null(Address::NAME)?;
    let cc = address(CC)?;
    let bcc = address(BCC)?;
    let reply = header("Reply-To", "help@example.test")?;
    let tracker = header("x-project-tracker", "541")?;
    let file = Attachment::object()?
        .with(Attachment::NAME, "note.html")?
        .with(Attachment::TYPE_, r#"text/html; charset="utf8""#)?
        .with(Attachment::CONTENT, b"<p>541</p>")?;
    let raw = Attachment::object()?
        .with(Attachment::NAME, "test.bin")?
        .with(Attachment::TYPE_, "application/octet-stream")?
        .with(Attachment::CONTENT, &[0, 255, 1, 2])?;
    let env = Envelope {
        cc: &[CC],
        bcc: &[BCC],
        reply_to: Some("help@example.test"),
        deadline: Some((Timestamp::parse(SINCE)?, Timestamp::parse(UNTIL)?)),
        ..envelope()
    };
    let evidence = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let expected = format!(
        concat!(
            r#"{{"from":{{"email":"billing@mail.example.test","name":"Billing"}},"to":[{{"email":"buyer+541@example.test","name":null}}],"#,
            r#""cc":[{{"email":"ops@example.test"}}],"bcc":[{{"email":"archive@example.test"}}],"subject":"Order 541","#,
            r#""text":"Test\nreceipt","html":"<p>Test</p>","project_id":"{}","#,
            r#""attachments":[{{"name":"note.html","type":"text/html; charset=\"utf8\"","content":"PHA+NTQxPC9wPg=="}},"#,
            r#"{{"name":"test.bin","type":"application/octet-stream","content":"AP8BAg=="}}],"send_before":"2026-03-02T04:05:06Z","#,
            r#""additional_headers":[{{"key":"Reply-To","value":"help@example.test"}},{{"key":"x-project-tracker","value":"541"}}]}}"#
        ),
        PROJECT
    );
    let response = format!(
        r#"{{"emails":[{},{},{}]}}"#,
        message(OTHER, CC, "cc", "new"),
        message(EMAIL, TO, "to", "new"),
        message(BLOCK, BCC, "bcc", "new")
    );
    let result = approved(&evidence).exchange(
        CreateEmail::request(&from, &[&to], SUBJECT, PROJECT)?
            .with(CreateEmail::HTML, "<p>Test</p>")?
            .with(CreateEmail::TEXT, "Test\nreceipt")?
            .with(CreateEmail::BCC, &[&bcc])?
            .with(CreateEmail::CC, &[&cc])?
            .with(CreateEmail::SEND_BEFORE, UNTIL)?
            .with(CreateEmail::ATTACHMENTS, &[&file, &raw])?
            .with(CreateEmail::ADDITIONAL_HEADERS, &[&reply, &tracker])?,
        Method::Post,
        &format!("{BASE}/emails"),
        Some(&expected),
        &response,
    );
    let emails = result
        .data()?
        .get(CreateEmailResponse::EMAILS)?
        .required()?;
    assert_eq!(emails.len(), 3);
    for email in emails.iter() {
        let email = email?;
        assert!(
            email
                .get(Email::STATUS)?
                .required()?
                .inspect(|s| s == "new")?
        );
        assert_eq!(
            format!("{:?}", email.get(Email::MAIL_RCPT)?.required()?),
            "Observed([redacted])"
        );
    }
    Ok(())
}

#[test]
fn status_cancellation_and_terminal_state_require_the_same_identity() -> Result<()> {
    let path = format!("{BASE}/emails/{EMAIL}");
    let read = |state| -> Result<_> {
        Ok(cx().exchange(
            GetEmail::request(EMAIL)?,
            Method::Get,
            &path,
            None,
            &message(EMAIL, TO, "to", state),
        ))
    };
    let current = read("new")?;
    let evidence = EmailReview::Cancel(&current);
    let req = CancelEmail::request(EMAIL)?;
    cx().rejects(&req, ContractError::Intent);
    approved(&evidence).rejects(&CancelEmail::request(OTHER)?, ContractError::Scope);
    for state in ["sent", "failed", "canceled", "unknown", "future"] {
        let finished = read(state)?;
        approved(&EmailReview::Cancel(&finished)).rejects(&req, ContractError::Intent);
    }
    let path = format!("{path}/cancel");
    for bad in [
        message(EMAIL, CC, "to", "canceled"),
        message(EMAIL, TO, "to", "sent"),
        message(OTHER, TO, "to", "canceled"),
    ] {
        rejected(
            approved(&evidence),
            &req,
            Method::Post,
            &path,
            Some("{}"),
            &bad,
        )?;
    }
    let _ = approved(&evidence).exchange(
        req,
        Method::Post,
        &path,
        Some("{}"),
        &message(EMAIL, TO, "to", "canceled"),
    );
    Ok(())
}

fn bounced() -> String {
    message(EMAIL,TO,"to","failed").replace(r#""status":"failed""#,
        r#""status":"failed","flags":["hard_bounce","mailbox_not_found"],"try_count":2,"last_tries":[{"rank":2,"code":550,"message":"Mailbox unavailable","tried_at":"2026-03-01T10:01:00Z"},{"rank":1,"code":0,"message":"Transient connection failure"}]"#)
}

#[test]
fn filters_escape_addresses_and_retain_bounce_history() -> Result<()> {
    let source = read_domain("checked")?;
    let evidence = EmailReview::Domain(&source);
    let list = ListEmails::request()?
        .with(ListEmails::PAGE, 1)?
        .with(ListEmails::PAGE_SIZE, 2)?
        .with(ListEmails::PROJECT_ID, PROJECT)?
        .with(ListEmails::DOMAIN_ID, DOMAIN)?
        .with(ListEmails::MESSAGE_ID, MSG)?
        .with(ListEmails::MAIL_FROM, FROM)?
        .with(ListEmails::MAIL_RCPT, TO)?
        .with(ListEmails::SINCE, SINCE)?
        .with(ListEmails::UNTIL, UNTIL)?
        .with(ListEmails::STATUSES, &["sent", "failed"])?
        .with(ListEmails::SUBJECT, SUBJECT)?
        .with(ListEmails::SEARCH, "buyer+541")?
        .with(ListEmails::ORDER_BY, "created_at_desc")?
        .with(ListEmails::FLAGS, &["hard_bounce", "mailbox_not_found"])?;
    let path = format!(
        "{BASE}/emails?page=1&page_size=2&project_id={PROJECT}&domain_id={DOMAIN}&message_id={MSG}&since=2026-03-01T04%3A05%3A06Z&until=2026-03-02T04%3A05%3A06Z&mail_from=billing%40mail.example.test&mail_rcpt=buyer%2B541%40example.test&statuses=sent&statuses=failed&subject=Order%20541&search=buyer%2B541&order_by=created_at_desc&flags=hard_bounce&flags=mailbox_not_found"
    );
    let reply = format!(r#"{{"total_count":1,"emails":[{}]}}"#, bounced());
    cx().rejects(&list, ContractError::Intent);
    for bad in [
        reply.replace(TO, CC),
        reply.replace(MSG, OTHER),
        reply.replace("failed", "new"),
        reply.replace("hard_bounce", "spam"),
        reply.replace("2026-03-01T10", "2026-02-28T10"),
    ] {
        rejected(approved(&evidence), &list, Method::Get, &path, None, &bad)?;
    }
    let result = approved(&evidence).exchange(list, Method::Get, &path, None, &reply);
    assert_eq!(result.page().map(Page::count), Some(1));
    let emails = result.data()?.get(ListEmailsResponse::EMAILS)?.required()?;
    let item = emails.iter().next().ok_or(ContractError::Missing)??;
    let attempts = item.get(Email::LAST_TRIES)?.required()?;
    let first = attempts.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(first.get(EmailTry::CODE)?.required()?, 550);
    let _ = cx().exchange(
        ListEmails::request()?
            .with(ListEmails::PROJECT_ID, PROJECT)?
            .with(ListEmails::MAIL_TO, TO)?,
        Method::Get,
        &format!("{BASE}/emails?project_id={PROJECT}&mail_to=buyer%2B541%40example.test"),
        None,
        &reply,
    );
    Ok(())
}

#[test]
fn sender_scope_date_order_and_activity_totals_are_non_optional() -> Result<()> {
    cx().rejects(&GetStatistics::request()?, ContractError::Scope);
    cx().rejects(&ListEmails::request()?, ContractError::Scope);
    cx().rejects(
        &ListEmails::request()?
            .with(ListEmails::MAIL_RCPT, TO)?
            .with(ListEmails::MAIL_TO, TO)?,
        ContractError::Combination,
    );
    cx().rejects(
        &ListEmails::request()?
            .with(ListEmails::SINCE, SINCE)?
            .with(ListEmails::UNTIL, "2026-03-01T05:05:06+01:00")?,
        ContractError::Combination,
    );
    cx().rejects(
        &ListEmails::request()?.with(ListEmails::MAIL_RCPT, "to@example.test\n")?,
        ContractError::Value,
    );
    cx().rejects(
        &ListEmails::request()?.with(ListEmails::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    let source = read_domain("checked")?;
    let evidence = EmailReview::Domain(&source);
    approved(&evidence).rejects(
        &GetStatistics::request()?
            .with(GetStatistics::DOMAIN_ID, DOMAIN)?
            .with(GetStatistics::MAIL_FROM, CC)?,
        ContractError::Scope,
    );
    let req = GetStatistics::request()?
        .with(GetStatistics::PROJECT_ID, PROJECT)?
        .with(GetStatistics::DOMAIN_ID, DOMAIN)?
        .with(GetStatistics::MAIL_FROM, FROM)?
        .with(GetStatistics::SINCE, SINCE)?
        .with(GetStatistics::UNTIL, UNTIL)?;
    let path = format!(
        "{BASE}/statistics?project_id={PROJECT}&domain_id={DOMAIN}&since=2026-03-01T04%3A05%3A06Z&until=2026-03-02T04%3A05%3A06Z&mail_from=billing%40mail.example.test"
    );
    let reply = r#"{"total_count":10,"new_count":0,"sending_count":2,"sent_count":6,"failed_count":1,"canceled_count":1}"#;
    rejected(
        approved(&evidence),
        &req,
        Method::Get,
        &path,
        None,
        &reply.replace("10", "8"),
    )?;
    let stats = approved(&evidence).exchange(req, Method::Get, &path, None, reply);
    assert_eq!(stats.data()?.get(Statistics::SENT_COUNT)?.required()?, 6);
    Ok(())
}

#[test]
fn malformed_attempts_or_aliases_cannot_be_cancel_evidence() -> Result<()> {
    let source = bounced();
    for bad in [
        source.replace("550", "700"),
        source.replace("550", "-1"),
        source.replace("hard_bounce", "mailbox_not_found"),
        source.replace(r#""rank":2"#, r#""rank":1"#),
        source.replace(r#""try_count":2"#, r#""try_count":1"#),
        source.replace(
            r#""mail_rcpt":"#,
            r#""rcpt_to":"other@example.test","mail_rcpt":"#,
        ),
        source.replace(PROJECT, OTHER),
        source.replace(FROM, "a@example.test,b@example.test"),
        source.replace("2026-03-01T10:01", "2026-02-26T10:01"),
    ] {
        rejected(
            cx(),
            &GetEmail::request(EMAIL)?,
            Method::Get,
            &format!("{BASE}/emails/{EMAIL}"),
            None,
            &bad,
        )?;
    }
    Ok(())
}
