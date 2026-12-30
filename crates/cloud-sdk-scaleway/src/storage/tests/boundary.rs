use super::*;
use crate::wire::xml::Field;

#[test]
fn routes_and_closed_matrix() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let mut service = EndpointStorage::new();
    let root = ok(Storage::new(
        client.project(),
        Region::FrPar,
        S3Address::Regional,
        &mut service,
    ));
    let key = ok(ObjectKey::new("a b/+/x\u{00e9}/"));
    assert_eq!(
        ok(client.route(Action::GetObject, Some(key))).as_str(),
        "/a%20b/%2B/x%C3%A9/"
    );
    assert_eq!(
        ok(client.route(Action::GetObjectTagging, Some(key))).as_str(),
        "/a%20b/%2B/x%C3%A9/?tagging"
    );
    assert_eq!(Action::ALL.len(), 57);
    for (i, &a) in Action::ALL.iter().enumerate() {
        let standard = match a {
            Action::OptionsObject | Action::PostObject => a.name(),
            _ => a.standard(),
        };
        assert_eq!(
            a.contract_id().strip_prefix("s3/2006-03-01/"),
            Some(standard)
        );
        assert_eq!(a.contract_sha256().len(), 64);
        assert!(
            a.contract_sha256()
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert!(
            !Action::ALL
                .iter()
                .take(i)
                .any(|p| p.contract_id() == a.contract_id()
                    || p.contract_sha256() == a.contract_sha256())
        );
        assert_eq!(Action::lookup(a.name()), Ok(a));
        assert_eq!(Action::lookup(a.standard()), Ok(a));
        let target = if a == Action::ListBuckets {
            root
        } else {
            client
        };
        let object = a.template().contains("{Key+}");
        assert!(target.route(a, object.then_some(key)).is_ok());
        assert_eq!(target.route(a, (!object).then_some(key)), Err(Error::Scope));
    }
    assert_eq!(Action::lookup("PutObjectCopy"), Ok(Action::CopyObject));
    for name in [
        "ListParts",
        "GetBucketNotification",
        "GetBucketLifecycle",
        "PutBucketLifecycle",
        "PutBucketNotification",
        "putobject",
        "GetBucketReplication",
        "GetPublicAccessBlock",
    ] {
        assert_eq!(Action::lookup(name), Err(Error::Unsupported));
    }
    assert_eq!(root.route(Action::CreateBucket, None), Err(Error::Scope));
    assert_eq!(client.route(Action::ListBuckets, None), Err(Error::Scope));
    for value in [
        "", "/", "/key", "x//y", "./y", "x/..", "x%2F", "#", "\\", "?", "\n",
    ] {
        assert_eq!(ObjectKey::new(value), Err(Error::Input));
    }
    assert!(ObjectKey::new(&"a".repeat(1025)).is_err());
    let dotted = ok(BucketName::new("other.example"));
    let mut path = EndpointStorage::new();
    assert!(
        Storage::new(
            client.project(),
            Region::ItMil,
            S3Address::VirtualHosted(dotted),
            &mut path
        )
        .is_err()
    );
    let path = ok(Storage::new(
        client.project(),
        Region::ItMil,
        S3Address::Path(dotted),
        &mut path,
    ));
    assert_eq!(path.endpoint().host(), "s3.it-mil.scw.cloud");
    assert_eq!(
        ok(path.route(Action::GetObject, Some(key))).as_str(),
        "/other.example/a%20b/%2B/x%C3%A9/"
    );
}

fn request(client: Storage<'_>) -> Request<'_, Text> {
    let action = Action::GetBucketLocation;
    Request {
        data: request::Data {
            check: request::Check::None,
            client,
            action,
            intent: Intent::Read,
            key: None,
            target: ok(client.route(action, None)),
            headers: vec![],
            payload: b"",
            document: None,
            binary: None,
            version: None,
            session: None,
            rules: request::Rules {
                statuses: &[StatusCode::OK],
                media: ok(execute::xml_media()).to_vec(),
                headers: vec![
                    ok(HeaderName::new("content-type")),
                    ok(HeaderName::new("x-amz-bucket-region")),
                ],
                limit: 2048,
            },
        },
        decode: |_, r| xml::document(r.body(), Field::text("LocationConstraint"), xml::value),
    }
}

#[test]
fn single_handoff_all_modes() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let creds = credentials(client);
    let mock = Mock::new(
        client,
        200,
        XML,
        b"<LocationConstraint>fr-par</LocationConstraint>",
    );
    let mut body = [1; ERROR_LIMIT];
    let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
    for mode in 0..3 {
        let q = ok(request(client).approve(Action::GetBucketLocation, Intent::Read, budget()));
        let scratch = Scratch {
            body: &mut body,
            headers: &mut headers,
        };
        let access = Access::Signed(producer::access(&creds));
        let response = match mode {
            0 => q.execute_blocking(&mock, access, scratch),
            1 => {
                fn send<F: Future + Send>(f: F) -> F::Output {
                    ready(f)
                }
                send(q.execute_async(&mock, access, scratch))
            }
            _ => ready(q.execute_local_async(&mock, access, scratch)),
        };
        assert_eq!(ok(response).value.as_str(), "fr-par");
        assert_eq!(body, [0; ERROR_LIMIT]);
        assert_eq!(headers, [0; MAX_RESPONSE_HEADER_BYTES]);
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 3);
}

#[test]
fn no_handoff_with_wrong_intent_expiry_origin_project_or_auth() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let mut other = EndpointStorage::new();
    let peer = ok(Storage::new(
        ok(ProjectId::new(OTHER)),
        client.region(),
        client.address,
        &mut other,
    ));
    let mut mock = Mock::new(client, 200, XML, b"");
    for (a, i) in [
        (Action::GetBucketLocation, Intent::Write),
        (Action::GetBucketAcl, Intent::Read),
    ] {
        assert!(matches!(
            request(client).approve(a, i, budget()),
            Err(Error::Consent)
        ));
    }
    let creds = credentials(client);
    let wrong = credentials(peer);
    let send = |mock: &Mock<'_>, access: Access<'_>| {
        let q = ok(request(client).approve(Action::GetBucketLocation, Intent::Read, budget()));
        q.execute_blocking(
            mock,
            access,
            Scratch {
                body: &mut [1; ERROR_LIMIT],
                headers: &mut [1; MAX_RESPONSE_HEADER_BYTES],
            },
        )
        .err()
    };
    assert_eq!(
        send(&mock, Access::Signed(producer::access(&wrong))),
        Some(Error::Signing)
    );
    assert_eq!(
        send(&mock, Access::Anonymous(&producer::CLOCK)),
        Some(Error::Signing)
    );
    assert_eq!(
        send(
            &mock,
            Access::Signed(SigningSnapshot {
                clock: &producer::Clock(1_700_000_060),
                ..producer::access(&creds)
            })
        ),
        Some(Error::Consent)
    );
    mock.endpoint = ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "other.example",
        443,
        "/",
    ));
    assert_eq!(
        send(&mock, Access::Signed(producer::access(&creds))),
        Some(Error::Scope)
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn unpolled_and_staged_cancellation_scrub() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let mut mock = Mock::new(client, 200, XML, b"partial");
    mock.pending = true;
    let creds = credentials(client);
    for poll in [false, true] {
        let q = ok(request(client).approve(Action::GetBucketLocation, Intent::Read, budget()));
        let mut body = [1; ERROR_LIMIT];
        let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
        {
            let scratch = Scratch {
                body: &mut body,
                headers: &mut headers,
            };
            let mut future =
                pin!(q.execute_async(&mock, Access::Signed(producer::access(&creds)), scratch));
            if poll {
                assert!(
                    future
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                );
            }
        }
        assert_eq!(body, [0; ERROR_LIMIT]);
        assert_eq!(headers, [0; MAX_RESPONSE_HEADER_BYTES]);
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn fail_closed_xml_status_region_and_media() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let send = |status, headers: &[(&str, &str)], wire: &[u8]| {
        let creds = credentials(client);
        let q = ok(request(client).approve(Action::GetBucketLocation, Intent::Read, budget()));
        let mock = Mock::new(client, status, headers, wire);
        let result = q.execute_blocking(
            &mock,
            Access::Signed(producer::access(&creds)),
            Scratch {
                body: &mut [1; ERROR_LIMIT],
                headers: &mut [1; MAX_RESPONSE_HEADER_BYTES],
            },
        );
        assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
        result.err()
    };
    let valid = b"<LocationConstraint>fr-par</LocationConstraint>";
    assert_eq!(
        send(301, &[], b""),
        Some(Error::Service {
            status: 301,
            code: Code::Region
        })
    );
    assert_eq!(
        send(
            403,
            XML,
            b"<Error><Code>AccessDenied</Code><Message>private</Message></Error>"
        ),
        Some(Error::Service {
            status: 403,
            code: Code::Denied
        })
    );
    assert_eq!(
        send(200, &[("x-amz-bucket-region", "nl-ams")], valid),
        Some(Error::Scope)
    );
    for headers in [
        &[("content-type", "text/html")][..],
        &[("not-admitted", "value")][..],
        &[],
    ] {
        assert_eq!(send(200, headers, valid), Some(Error::Response));
    }
    assert_eq!(send(202, XML, valid), Some(Error::Response));
    for body in [
        "<LocationConstraint xmlns=\"https://foreign.invalid/\">fr-par</LocationConstraint>",
        "<LocationConstraint><extra/></LocationConstraint>",
        "<!DOCTYPE foo><LocationConstraint>fr-par</LocationConstraint>",
        "<Error><Code>Other</Code><Code>SlowDown</Code></Error>",
        "<LocationConstraint>fr-par",
    ] {
        assert!(send(200, XML, body.as_bytes()).is_some());
    }
    assert_eq!(send(200, XML, &[0; 2049]), Some(Error::Limit));
}

#[test]
fn service_errors_use_valid_xml_or_fall_back_to_the_status() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let condition = "<Error><Code>PreconditionFailed</Code><Condition>If-Match</Condition></Error>";
    assert_eq!(
        xml::failure(412, condition.as_bytes()),
        Ok(Error::Service {
            status: 412,
            code: Code::Precondition
        })
    );
    for (status, body, code) in [
        (412, condition, Code::Precondition),
        (
            400,
            "<Error><Code>BadDigest</Code><ExpectedDigest>x</ExpectedDigest><CalculatedDigest>y</CalculatedDigest></Error>",
            Code::Digest,
        ),
        (
            412,
            "<Error><Code>SlowDown</Code><Unknown/></Error>",
            Code::Precondition,
        ),
        (503, "<Error><Code>SlowDown", Code::Other),
    ] {
        let result = exchange(
            || Ok(request(client)),
            Action::GetBucketLocation,
            Intent::Read,
            status,
            XML,
            body.as_bytes(),
        );
        assert_eq!(result.err(), Some(Error::Service { status, code }));
    }
}

#[test]
fn ranged_head_requires_exact_metadata_for_both_success_statuses() {
    use object::{Object, Range, Read};
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let id = ok(Object::current("object"));
    let read = Read {
        range: Some(Range { first: 3, last: 5 }),
        total: Some(7),
        ..Default::default()
    };
    let head = |read, status, range: &str| {
        exchange(
            || client.head_object(id, read),
            Action::HeadObject,
            Intent::Read,
            status,
            &[
                ("etag", "v1"),
                ("content-length", "3"),
                ("content-range", range),
            ],
            b"",
        )
    };
    for status in [200, 206] {
        let metadata = ok(head(read, status, "bytes 3-5/7")).value;
        assert_eq!(metadata.range, read.range);
        assert_eq!((metadata.length, metadata.total), (3, 7));
        assert_eq!(
            head(read, status, "bytes 2-4/7").err(),
            Some(Error::Integrity)
        );
    }
    assert_eq!(
        head(Read::default(), 206, "bytes 3-5/7").err(),
        Some(Error::Response)
    );
}

#[test]
fn short_response_scratch_is_cleaned_before_handoff() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let mock = Mock::new(client, 200, XML, b"");
    let creds = credentials(client);
    for (n, h) in [
        (ERROR_LIMIT - 1, MAX_RESPONSE_HEADER_BYTES),
        (ERROR_LIMIT, MAX_RESPONSE_HEADER_BYTES - 1),
    ] {
        let q = ok(request(client).approve(Action::GetBucketLocation, Intent::Read, budget()));
        let mut body = vec![1; n];
        let mut headers = vec![2; h];
        assert_eq!(
            q.execute_blocking(
                &mock,
                Access::Signed(producer::access(&creds)),
                Scratch {
                    body: &mut body,
                    headers: &mut headers
                }
            )
            .err(),
            Some(Error::Limit)
        );
        assert!(headers.iter().chain(&body).all(|b| *b == 0));
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
}
