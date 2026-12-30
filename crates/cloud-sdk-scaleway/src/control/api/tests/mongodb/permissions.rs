use super::*;
use cloud_sdk_sanitization::SecretBuffer;

#[test]
fn switching_review_account_location_operation_or_secret_storage_is_not_consent() -> Result<()> {
    let source = parent()?;
    let password = sample_password(12);
    let mut buffer = password.as_bytes().to_vec();
    {
        let guard = SecretBuffer::new(&mut buffer);
        let value = ok(core::str::from_utf8(guard.as_slice()));
        assert!(value == password, "password copy changed the contents");
        assert!(
            !core::ptr::eq(value, password.as_str()),
            "password storage must differ"
        );
        let request = v1::CreateUser::request(ID, "report", value)?;
        let approved_request = review(&request)
            .instance(&source)
            .change(Change::CreateUser);
        let cx = approved(&approved_request);
        let client = cx.client::<v1::CreateUser>(&[]);
        let prepared = client.prepare(&request, cx.intent)?;
        let debug = format!("{request:?}");
        assert!(
            !debug.contains(value),
            "CreateUser debug exposed the password"
        );
        assert!(
            debug == "Record([redacted])",
            "unexpected CreateUser debug format"
        );
        prepared.inspect(|_, _, body| assert!(body.is_some()))?;
        for intent in [
            Intent::default().mongodb(&approved_request),
            Intent::default().sensitive(),
            cx.intent.accept_contract(),
            cx.intent.mongodb(&MongoDbReview::default()),
        ] {
            Case { intent, ..scope() }.rejects(&request, ContractError::Intent);
        }
        let other_case = MongoDbReview::for_request(project(), Region::NlAms, &request)
            .instance(&source)
            .change(Change::CreateUser);
        approved(&other_case).rejects(&request, ContractError::Intent);
        let other_account = MongoDbReview::for_request(org(), Region::FrPar, &request)
            .instance(&source)
            .change(Change::CreateUser);
        approved(&other_account).rejects(&request, ContractError::Intent);
        cx.rejects(
            &v1::CreateUser::request(ID, "report", &password)?,
            ContractError::Intent,
        );
        cx.rejects(
            &v1::CreateUser::request(ID, "other", value)?,
            ContractError::Intent,
        );
        cx.rejects(
            &v1::CreateUser::request(COPY, "report", value)?,
            ContractError::Intent,
        );
        cx.rejects(
            &v1::UpdateUser::request(ID, "report", value)?,
            ContractError::Intent,
        );
        cx.rejects(
            &alpha::CreateUser::request(ID, "report", value)?,
            ContractError::Intent,
        );
        assert!(client.transport.is_complete());
    }
    assert!(buffer.iter().all(|v| *v == 0));
    Ok(())
}

#[test]
fn privileged_grants_empty_replacements_and_ambiguous_role_scope_are_rejected() -> Result<()> {
    use v1::{SetUserRole, UserRole};
    let db = parent()?;
    let users = access::users(&db)?;
    let basic = Change::ReplaceRoles {
        elevated: false,
        revoke_all: false,
    };
    let check = |grants: &[&Record<'_, UserRole>], error| -> Result<()> {
        let req = SetUserRole::request(ID, "report", grants)?;
        let checked = review(&req).instance(&db).users(&users).change(basic);
        approved(&checked).rejects(&req, error);
        Ok(())
    };
    for role in ["read_write", "sync", "db_admin"] {
        let grant = UserRole::object()?
            .with(UserRole::ROLE, role)?
            .with(UserRole::DATABASE_NAME, "orders")?;
        check(&[&grant], ContractError::Intent)?;
    }
    let read = || UserRole::object()?.with(UserRole::ROLE, "read");
    let primary = read()?.with(UserRole::DATABASE_NAME, "orders")?;
    check(&[&primary, &primary], ContractError::Duplicate)?;
    check(
        &[&primary, &read()?.with(UserRole::ANY_DATABASE, true)?],
        ContractError::Duplicate,
    )?;
    check(
        &[&read()?.with(UserRole::DATABASE_NAME, "admin")?],
        ContractError::Intent,
    )?;
    check(
        &[&read()?.with(UserRole::DATABASE_NAME, "bad.name")?],
        ContractError::Value,
    )?;
    check(
        &[&read()?.with(UserRole::ANY_DATABASE, true)?],
        ContractError::Intent,
    )?;
    check(
        &[&read()?.with(UserRole::ANY_DATABASE, false)?],
        ContractError::Combination,
    )?;
    check(
        &[&read()?
            .with(UserRole::ANY_DATABASE, true)?
            .with(UserRole::DATABASE_NAME, "orders")?],
        ContractError::Combination,
    )?;
    check(
        &[&UserRole::object()?.with(UserRole::DATABASE_NAME, "orders")?],
        ContractError::Missing,
    )?;
    check(
        &[&UserRole::object()?
            .with(UserRole::ROLE, "unknown_role")?
            .with(UserRole::ANY_DATABASE, true)?],
        ContractError::Value,
    )?;
    check(&[&read()?], ContractError::Combination)?;
    check(&[], ContractError::Intent)?;
    check(&[&primary; 65], ContractError::Limit)?;
    Ok(())
}

#[test]
fn user_identity_secret_limits_and_malformed_grants() -> Result<()> {
    let source = parent()?;
    let password = sample_password(12);
    let blank = " ".repeat(password.len());
    for (name, pw, error) in [
        ("1invalid", password.as_str(), ContractError::Value),
        ("bad", &sample_password(0), ContractError::Value),
        ("bad", &blank, ContractError::Value),
        ("bad", &format!("{blank}\t{blank}"), ContractError::Value),
        ("bad", &format!("{password}\n"), ContractError::Value),
        ("bad", &sample_password(1025), ContractError::Limit),
        (&"u".repeat(64), password.as_str(), ContractError::Limit),
    ] {
        let req = v1::CreateUser::request(ID, name, pw)?;
        approved(&review(&req).instance(&source).change(Change::CreateUser)).rejects(&req, error);
    }
    let req = v1::ListUsers::request(ID)?;
    let checked = review(&req).instance(&source);
    let path = format!("{V1}/instances/{ID}/users");
    for entry in [
        access::USER.replace("read", "unknown_role"),
        access::USER.replace(r#""database_name":"orders""#, r#""any_database":false"#),
        access::USER.replace(r#""database_name":"orders""#, r#""database":"orders""#),
        access::USER.replace(r#""role":"read""#, r#""role":"read","any_database":true"#),
        access::USER.replace("report", "1invalid"),
        format!("{},{}", access::USER, access::USER),
    ] {
        approved(&checked).rejects_body(
            &req,
            &path,
            &format!(r#"{{"users":[{entry}],"total_count":2}}"#),
        );
    }
    let page = access::users(&source)?;
    let delete = v1::DeleteUser::request(ID, "someone")?;
    approved(
        &review(&delete)
            .instance(&source)
            .users(&page)
            .change(Change::DeleteUser),
    )
    .rejects(&delete, ContractError::Scope);
    Ok(())
}

#[test]
fn certificate_requires_sensitive_consent_parent_and_well_formed_file() -> Result<()> {
    let db = parent()?;
    let request = v1::GetInstanceCertificate::request(ID)?;
    let checked = review(&request).instance(&db);
    Case {
        intent: Intent::default().mongodb(&checked),
        ..scope()
    }
    .rejects(&request, ContractError::Intent);
    approved(&review(&request)).rejects(&request, ContractError::Intent);
    let wrong = v1::GetInstanceCertificate::request(COPY)?;
    approved(&review(&wrong).instance(&db)).rejects(&wrong, ContractError::Scope);
    for data in [
        CERT.replace("ca.pem", "../ca.pem"),
        CERT.replace("Y2VydA==", "!"),
        CERT.replace("Y2VydA==", ""),
        CERT.replace("application/x-pem-file", "text/html"),
        CERT.replace("ca.pem", "name\",\"private_key\":\"fixture"),
        format!(
            r#"{{"name":"ca.pem","content_type":"text/plain","content":"Y2VydA==","project_id":"{ORG}"}}"#
        ),
    ] {
        approved(&checked).rejects_body(
            &request,
            &format!("{V1}/instances/{ID}/certificate"),
            &data,
        );
    }
    Ok(())
}

#[test]
fn certificate_encoded_limit_and_oversized_management_documents_clear_storage() -> Result<()> {
    use cloud_sdk::operation::PreparedExecutionError;
    use cloud_sdk_testkit::MockError;
    use v1::GetInstanceCertificate as Read;
    let db = parent()?;
    let request = Read::request(ID)?;
    let checked = review(&request).instance(&db);
    let cx = approved(&checked);
    let path = format!("{V1}/instances/{ID}/certificate");
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    let at = CERT.replace("Y2VydA==", &"QUFB".repeat(65_536));
    let over = CERT.replace("Y2VydA==", &"QUFB".repeat(65_537));
    let fixtures = [
        ok(FixtureBody::new(at.as_bytes())),
        ok(FixtureBody::new(over.as_bytes())),
        ok(FixtureBody::repeated(
            b' ',
            cloud_sdk_testkit::MAX_FIXTURE_BODY_BYTES,
        )),
    ];
    for (i, payload) in fixtures.into_iter().enumerate() {
        let cases = [MockExchange::new(
            expected,
            ResponseFixture::success(payload).with_content_type("application/json"),
        )];
        let client = cx.client::<Read>(&cases);
        let mut bytes = alloc::vec![1;payload.len()];
        let mut scratch = [1; 1024];
        let result = client.read_blocking(&request, cx.intent, WALL, &mut bytes, &mut scratch);
        match i {
            0 => assert!(result.is_ok()),
            1 => assert!(matches!(
                result,
                Err(CallError::Decode(ContractError::Limit))
            )),
            _ => {
                let Err(CallError::Execute(error)) = result else {
                    return Err(ContractError::Value);
                };
                assert!(matches!(
                    error.execution(),
                    Some(PreparedExecutionError::Transport(
                        MockError::ResponseBufferTooSmall
                    ))
                ));
            }
        }
        // The capped writer rejects the last fixture before the mock can
        // commit its response, even with a larger caller-provided slice.
        assert_eq!(client.transport.is_complete(), i < 2);
        assert!(bytes.iter().chain(&scratch).all(|v| *v == 0));
    }
    Ok(())
}
