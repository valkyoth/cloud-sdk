use super::*;

#[test]
fn sender_must_match_a_fresh_checked_domain_and_the_review() -> Result<()> {
    let from = address(FROM)?;
    let to = address(TO)?;
    let list = [&to];
    let request = CreateEmail::request(&from, &list, SUBJECT, PROJECT)?
        .with(CreateEmail::HTML, "<p>receipt</p>")?;
    cx().rejects(&request, ContractError::Intent);
    let env = envelope();
    for state in [
        "revoked",
        "unchecked",
        "pending",
        "invalid",
        "unknown",
        "future",
        "locked",
    ] {
        let domain = read_domain(state)?;
        approved(&EmailReview::Send {
            domain: &domain,
            envelope: &env,
        })
        .rejects(&request, ContractError::Intent);
    }
    let source = read_domain("checked")?;
    let evidence = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let case = approved(&evidence);
    Case {
        intent: Intent::default().email(&evidence),
        ..case
    }
    .rejects(&request, ContractError::Intent);
    let different = Case {
        account: AccountScope::Project(ok(ProjectId::new(OTHER))),
        ..case
    };
    different.rejects(
        &CreateEmail::request(&from, &list, SUBJECT, OTHER)?.with(CreateEmail::TEXT, "x")?,
        ContractError::Scope,
    );
    for changed in [
        Envelope {
            from: "other@mail.example.test",
            ..env
        },
        Envelope { to: &[CC], ..env },
        Envelope { cc: &[CC], ..env },
        Envelope { bcc: &[BCC], ..env },
        Envelope {
            subject: "Other",
            ..env
        },
        Envelope {
            reply_to: Some(TO),
            ..env
        },
    ] {
        approved(&EmailReview::Send {
            domain: &source,
            envelope: &changed,
        })
        .rejects(&request, ContractError::Intent);
    }
    for sender in [
        "sender@evil.example.test",
        "sender@mail.example.test.evil.test",
    ] {
        case.rejects(
            &CreateEmail::request(&address(sender)?, &list, SUBJECT, PROJECT)?,
            ContractError::Scope,
        );
    }
    case.rejects(
        &CreateEmail::request(&from, &list, SUBJECT, PROJECT)?,
        ContractError::Missing,
    );
    case.rejects(
        &CreateEmail::request(&from, &list, SUBJECT, PROJECT)?.with(CreateEmail::TEXT, "\0")?,
        ContractError::Value,
    );
    case.rejects(
        &CreateEmail::request(&from, &list, SUBJECT, PROJECT)?.with(CreateEmail::HTML, "  ")?,
        ContractError::Missing,
    );
    case.rejects(
        &CreateEmail::request(&from, &list, SUBJECT, PROJECT)?
            .with(CreateEmail::TEXT, "x")?
            .with(CreateEmail::SEND_BEFORE, UNTIL)?,
        ContractError::Intent,
    );
    let expired = Envelope {
        deadline: Some((Timestamp::parse(UNTIL)?, Timestamp::parse(SINCE)?)),
        ..env
    };
    approved(&EmailReview::Send {
        domain: &source,
        envelope: &expired,
    })
    .rejects(
        &CreateEmail::request(&from, &list, SUBJECT, PROJECT)?
            .with(CreateEmail::TEXT, "x")?
            .with(CreateEmail::SEND_BEFORE, SINCE)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn single_mailboxes_without_routing_injection_or_duplicate_delivery() -> Result<()> {
    let source = read_domain("checked")?;
    let from = address(FROM)?;
    let to = address(TO)?;
    let env = envelope();
    let review = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let case = approved(&review);
    case.rejects(
        &CreateEmail::request(&from, &[], SUBJECT, PROJECT)?,
        ContractError::Missing,
    );
    case.rejects(
        &CreateEmail::request(&from, &[&Address::object()?], SUBJECT, PROJECT)?,
        ContractError::Missing,
    );
    case.rejects(
        &CreateEmail::request(&from, &[&to; 101], SUBJECT, PROJECT)?,
        ContractError::Limit,
    );
    for bad in [
        "no-at",
        "x@@example.test",
        "<user@example.test>",
        "x\n@a.test",
        "a..b@example.test",
        ".a@example.test",
        "x.@example.test",
        "x@example.test, b@example.test",
        "a@example.test\r\nBcc: b@example.test",
        "a@bad_.test",
        "a@bad.test.",
        "a@localhost",
        "a@127.0.0.1",
        "a@example.test\u{2028}X",
    ] {
        case.rejects(
            &CreateEmail::request(&from, &[&address(bad)?], SUBJECT, PROJECT)?,
            ContractError::Value,
        );
    }
    case.rejects(
        &CreateEmail::request(
            &from,
            &[&address(TO)?.with(Address::NAME, "X\r\nTo: x")?],
            SUBJECT,
            PROJECT,
        )?,
        ContractError::Value,
    );
    case.rejects(
        &CreateEmail::request(&from, &[&to], "Title\u{2029}CC: a", PROJECT)?,
        ContractError::Value,
    );
    let dup = "BUYER+541@example.test";
    let bad = Envelope { bcc: &[dup], ..env };
    approved(&EmailReview::Send {
        domain: &source,
        envelope: &bad,
    })
    .rejects(
        &CreateEmail::request(&from, &[&to], SUBJECT, PROJECT)?
            .with(CreateEmail::BCC, &[&address(dup)?])?,
        ContractError::Duplicate,
    );
    case.rejects(
        &CreateEmail::request(&from, &[&to], SUBJECT, PROJECT)?
            .with(CreateEmail::BCC, &[&address(BCC)?])?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn headers_cannot_override_routing_or_add_hidden_recipients() -> Result<()> {
    let source = read_domain("checked")?;
    let env = envelope();
    let review = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let case = approved(&review);
    let from = address(FROM)?;
    let to = address(TO)?;
    let recipients = [&to];
    let request = || {
        CreateEmail::request(&from, &recipients, SUBJECT, PROJECT)?
            .with(CreateEmail::TEXT, "receipt")
    };
    for (name, value) in [
        ("X-Bad:Key", "x"),
        ("X-T", "x\r\nTo: extra@example.test"),
        ("X-Name", "\0"),
        ("X-Auth-Token", "reserved"),
        ("X-SMTPAPI", "reserved"),
        ("From", FROM),
        ("Reply-To", "a@example.test,b@example.test"),
        ("Bcc", BCC),
        ("cc", CC),
        ("Subject", SUBJECT),
        ("Return-Path", TO),
        ("Content-Type", "text/html"),
    ] {
        case.rejects(
            &request()?.with(CreateEmail::ADDITIONAL_HEADERS, &[&header(name, value)?])?,
            ContractError::Value,
        );
    }
    let one = header("X-Receipt", "1")?;
    let two = header("x-receipt", "2")?;
    case.rejects(
        &request()?.with(CreateEmail::ADDITIONAL_HEADERS, &[&one, &two])?,
        ContractError::Duplicate,
    );
    case.rejects(
        &request()?.with(CreateEmail::ADDITIONAL_HEADERS, &[&one; 33])?,
        ContractError::Limit,
    );
    case.rejects(
        &request()?.with(CreateEmail::ADDITIONAL_HEADERS, &[&header("Reply-To", CC)?])?,
        ContractError::Intent,
    );
    case.rejects(
        &request()?.with(CreateEmail::ADDITIONAL_HEADERS, &[&Header::object()?])?,
        ContractError::Missing,
    );
    let too_long = "x".repeat(995);
    case.rejects(
        &request()?.with(
            CreateEmail::ADDITIONAL_HEADERS,
            &[&header("X-Meta", &too_long)?],
        )?,
        ContractError::Limit,
    );
    Ok(())
}

fn file<'a>(name: &'a str, media: &'a str, bytes: &'a [u8]) -> Result<Record<'a, Attachment>> {
    Attachment::object()?
        .with(Attachment::NAME, name)?
        .with(Attachment::TYPE_, media)?
        .with(Attachment::CONTENT, bytes)
}

#[test]
fn attachment_shape_type_and_aggregate_api_bound_are_checked_before_encoding() -> Result<()> {
    let source = read_domain("checked")?;
    let env = envelope();
    let review = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let case = approved(&review);
    let from = address(FROM)?;
    let to = address(TO)?;
    let recipients = [&to];
    let request = || {
        CreateEmail::request(&from, &recipients, SUBJECT, PROJECT)?
            .with(CreateEmail::TEXT, "receipt")
    };
    for bad in [
        file("../file", "text/plain", b"data")?,
        file("bad\r\nX", "text/plain", b"data")?,
        file("file", "text/javascript", b"data")?,
        file("file", "text/plain\r\nBcc: extra", b"data")?,
        file("file", "text/plain; name=override", b"data")?,
        file("file", "image/jpeg", &[])?,
    ] {
        case.rejects(
            &request()?.with(CreateEmail::ATTACHMENTS, &[&bad])?,
            ContractError::Value,
        );
    }
    case.rejects(
        &request()?.with(CreateEmail::ATTACHMENTS, &[&Attachment::object()?])?,
        ContractError::Missing,
    );
    let bytes = alloc::vec![0;2_000_000];
    let max = file("sample.bin", "application/octet-stream", &bytes)?;
    let more = file("extra", "text/plain", b"x")?;
    case.rejects(
        &request()?.with(CreateEmail::ATTACHMENTS, &[&max, &more])?,
        ContractError::Limit,
    );
    case.rejects(
        &request()?.with(CreateEmail::ATTACHMENTS, &[&more; 33])?,
        ContractError::Limit,
    );
    let list = [&max];
    let message = request()?.with(CreateEmail::ATTACHMENTS, &list)?;
    let client = case.client::<CreateEmail>(&[]);
    let prepared = client.prepare(&message, case.intent)?;
    let len = prepared.inspect(|_, _, body| body.map(<[u8]>::len))?;
    assert!(matches!(len, Some(2_666_668..2_667_000)));
    assert!(client.transport.is_complete());
    Ok(())
}
