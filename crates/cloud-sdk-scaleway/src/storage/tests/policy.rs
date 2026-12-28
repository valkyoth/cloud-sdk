use super::*;
use crate::storage::access::policy::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];
const EXAMPLE: &str = r#"{
  "Version":"2023-04-17",
  "Id":"Only readers",
  "Statement":[{
    "Sid":"Delegate access",
    "Principal":{"SCW":"user_id:11111111-1111-4111-8111-111111111111"},
    "Action":["s3:ListBucket","s3:GetObject"],
    "Resource":["fixture-bucket","fixture-bucket/archive/*"],
    "Effect":"Allow",
    "Condition":{
       "IpAddress":{"aws:SourceIp":["192.0.2.0/24","2001:db8::/32"]},
       "Bool":{"aws:SecureTransport":"true"}
    }
  }]
}"#;

fn parse(c: Storage<'_>, body: &[u8]) -> Result<Policy> {
    exchange(
        || c.get_bucket_policy(),
        Action::GetBucketPolicy,
        Intent::Read,
        200,
        JSON,
        body,
    )
    .map(|p| p.value)
}

fn doc(s: Statement) -> Policy {
    Policy {
        id: None,
        statements: vec![s],
    }
}

fn condition(operator: Operator, key: Key, value: &str) -> Condition {
    Condition {
        operator,
        key,
        values: vec![ok(Text::new(value))],
    }
}

fn restricted() -> Statement {
    Statement {
        sid: Some(ok(Text::new("an \"escaped\" ID"))),
        principals: Principals::Scw(vec![
            Principal::Application(ok(Text::new(PROJECT))),
            Principal::User(ok(Text::new(OTHER))),
        ]),
        actions: vec![Permission::GetObject],
        resources: vec![Resource::Prefix(ok(Text::new("test/\"images\"")))],
        conditions: vec![
            condition(Operator::StringEquals, Key::SourceVpc, OTHER),
            condition(
                Operator::StringEquals,
                Key::Referer,
                "https://example.invalid/a",
            ),
            condition(
                Operator::DateLessThan,
                Key::CurrentTime,
                "2029-01-01T00:00:00Z",
            ),
        ],
    }
}

#[test]
fn round_trip_policy_escaped_and_singleton_forms() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let sample = ok(parse(c, EXAMPLE.as_bytes()));
    let compact = ok(serde_json::to_string(EXAMPLE));
    let wrapper = alloc::format!(r#"{{"Policy":{compact}}}"#);
    assert_eq!(ok(parse(c, wrapper.as_bytes())), sample);
    for policy in [sample, doc(restricted())] {
        let put = || c.put_bucket_policy(&policy);
        let req = ok(put());
        assert_eq!(req.header("content-type"), Some("application/json"));
        assert!(req.header("content-md5").is_some());
        assert_eq!(ok(parse(c, req.body())), policy);
        ok(exchange(
            put,
            Action::PutBucketPolicy,
            Intent::Security,
            200,
            &[],
            b"",
        ));
        let debug = alloc::format!("{policy:?}");
        assert!(!debug.contains(PROJECT));
        assert!(!debug.contains("readers"));
    }
    let del = || c.delete_bucket_policy();
    assert_eq!(
        ok(del())
            .approve(Action::DeleteBucketPolicy, Intent::Security, budget())
            .err(),
        Some(Error::Consent)
    );
    ok(exchange(
        del,
        Action::DeleteBucketPolicy,
        Intent::RemoveProtection,
        204,
        &[],
        b"",
    ));
}

#[test]
fn broad_grants_require_publish_and_status_is_explicit() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    for policy in [
        doc(Statement {
            principals: Principals::Everyone,
            ..restricted()
        }),
        doc(Statement {
            actions: vec![Permission::AllS3],
            ..restricted()
        }),
    ] {
        let put = || c.put_bucket_policy(&policy);
        assert_eq!(
            ok(put())
                .approve(Action::PutBucketPolicy, Intent::Security, budget())
                .err(),
            Some(Error::Consent)
        );
        ok(exchange(
            put,
            Action::PutBucketPolicy,
            Intent::Publish,
            200,
            &[],
            b"",
        ));
        assert_eq!(ok(parse(c, ok(put()).body())), policy);
    }
    let status = |raw: &[u8]| {
        exchange(
            || c.get_bucket_policy_status(),
            Action::GetBucketPolicyStatus,
            Intent::Read,
            200,
            XML,
            raw,
        )
    };
    assert!(
        ok(status(
            b"<PolicyStatus><IsPublic>true</IsPublic></PolicyStatus>"
        ))
        .value
        .public
    );
    for raw in [
        "<PolicyStatus/>",
        "<PolicyStatus><IsPublic>maybe</IsPublic></PolicyStatus>",
    ] {
        assert!(status(raw.as_bytes()).is_err());
    }
    assert!(Permission::parse("s3:ListMultipartUploadParts").is_ok());
    assert!(Action::lookup("ListParts").is_err());
    assert!(Permission::parse("s3:Get*").is_err());
}

#[test]
fn ambiguous_unknown_or_foreign_policy_data_fails_closed() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    for (from, to) in [
        ("fixture-bucket/archive", "other-bucket/archive"),
        ("fixture-bucket/archive", "fixture-bucket-extra/archive"),
        ("archive/*", "../archive/*"),
        ("archive/*", "other*"),
        ("s3:GetObject", "s3:*"),
        ("s3:GetObject", "s3:PutBucketPolicy"),
        ("s3:GetObject", "s3:GetObjectVersionTypo"),
        ("s3:ListBucket", "s3:GetObject"),
        ("user_id:", ""),
        ("user_id:", "AWS:"),
        ("2023-04-17", "2012-10-17"),
        ("Allow", "Deny"),
        ("192.0.2.0/24", "192.0.2.0/33"),
        ("2001:db8::/32", "2001:db8::/129"),
        ("aws:SecureTransport", "aws:Unknown"),
        ("IpAddress", "StringLike"),
        ("true", "invalid"),
        (r#""true""#, "true"),
        (r#""Version""#, r#""Version":"duplicate","Version""#),
        (r#""Version""#, r#""Versi\u006fn":"duplicate","Version""#),
        (r#""Allow""#, r#""Allow","NotPrincipal":"*""#),
        (r#""Allow""#, r#""Allow","Effect":"Allow""#),
        (r#""Allow""#, r#""Allow","Sid":null"#),
        ("Only readers", r"bad\u0000"),
    ] {
        let wire = EXAMPLE.replace(from, to);
        assert!(
            parse(c, wire.as_bytes()).is_err(),
            "unexpected acceptance: {from} -> {to}"
        );
    }
    for raw in [
        "{\"Version\":1}",
        "{}",
        "{\"Policy\":\"{}\",\"x\":\"y\"}",
        "[]",
        "{\"Statement\":[[[[[[[[[[\"too deep\"]]]]]]]]]]}",
    ] {
        assert!(parse(c, raw.as_bytes()).is_err());
    }
    assert!(parse(c, alloc::format!("{EXAMPLE} {{}}").as_bytes()).is_err());
}

#[test]
fn condition_compatibility_and_limits() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let put = |s| c.put_bucket_policy(&doc(s));
    for v in [
        condition(Operator::StringEquals, Key::SourceVpc, "not-a-uuid"),
        condition(Operator::IpAddress, Key::SourceIp, "::1/-1"),
        condition(
            Operator::DateGreaterThan,
            Key::CurrentTime,
            "2029-02-29T00:00:00Z",
        ),
        condition(Operator::DateLessThan, Key::EpochTime, "-1"),
        condition(Operator::Null, Key::IfMatch, "false"),
        condition(Operator::StringLike, Key::Prefix, "visible/*"),
    ] {
        assert!(
            put(Statement {
                conditions: vec![v],
                ..restricted()
            })
            .is_err()
        );
    }
    let valid = Statement {
        actions: vec![Permission::PutObject],
        conditions: vec![
            condition(Operator::Bool, Key::ObjectCreationOperation, "true"),
            condition(Operator::Null, Key::IfNoneMatch, "false"),
        ],
        ..restricted()
    };
    let expected = doc(valid);
    assert_eq!(
        ok(parse(c, ok(c.put_bucket_policy(&expected)).body())),
        expected
    );
    assert!(
        put(Statement {
            actions: vec![Permission::ListBucket],
            resources: vec![Resource::Bucket],
            conditions: vec![condition(Operator::StringLike, Key::Prefix, "visible/*")],
            ..restricted()
        })
        .is_ok()
    );
    assert!(
        put(Statement {
            resources: vec![Resource::Bucket],
            ..restricted()
        })
        .is_err()
    );
    assert!(
        put(Statement {
            resources: vec![Resource::Objects, Resource::Objects],
            ..restricted()
        })
        .is_err()
    );
    assert!(
        put(Statement {
            principals: Principals::Scw(vec![]),
            ..restricted()
        })
        .is_err()
    );
    assert!(
        c.put_bucket_policy(&Policy {
            id: None,
            statements: vec![restricted(), restricted()]
        })
        .is_err()
    );
    let duplicate = || condition(Operator::Bool, Key::SecureTransport, "true");
    assert!(
        put(Statement {
            conditions: vec![duplicate(), duplicate()],
            ..restricted()
        })
        .is_err()
    );
    let resources = (0..23)
        .map(|id| Resource::Prefix(ok(Text::new(&alloc::format!("{id}{}", "a".repeat(950))))))
        .collect();
    assert_eq!(
        put(Statement {
            resources,
            ..restricted()
        })
        .err(),
        Some(Error::Limit)
    );
}

pub(super) fn exercise() {
    round_trip_policy_escaped_and_singleton_forms();
    broad_grants_require_publish_and_status_is_explicit();
}
