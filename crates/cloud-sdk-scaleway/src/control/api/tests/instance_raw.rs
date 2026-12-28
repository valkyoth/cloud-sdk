use super::*;
use crate::identity::Zone;
use alloc::format;
use instance::v1::api::GetServerUserData;

const ID: &str = "33333333-3333-4333-8333-333333333333";

fn scoped() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default().sensitive(),
    }
}

#[test]
fn server_data_is_opaque_scoped_and_cleanup_owned() -> Result<()> {
    let cx = scoped();
    let request = GetServerUserData::request(ID, "cloud-init")?;
    Case {
        intent: Intent::default(),
        ..cx
    }
    .rejects(&request, ContractError::Intent);
    Case {
        account: org(),
        ..cx
    }
    .rejects(&request, ContractError::Scope);
    for invalid in ["", ".", "..", "line\nbreak"] {
        assert_eq!(
            GetServerUserData::request(ID, invalid).err(),
            Some(ContractError::Value)
        );
    }
    for invalid in ["/other", "x%2Fy", "bad?key", "n#section"] {
        cx.rejects(
            &GetServerUserData::request(ID, invalid)?,
            ContractError::Value,
        );
    }
    let path = format!("/instance/v1/zones/fr-par-1/servers/{ID}/user_data/cloud-init");
    let accept = [RequestHeader::accept(MediaType::TEXT_PLAIN)];
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&accept)));
    for (payload, media, valid) in [
        (b"".as_slice(), "text/plain", true),
        (b"\0\xffinit", "application/octet-stream", true),
        (
            b"{\"content\":\"not a File\"}",
            "text/plain; charset=utf-8",
            true,
        ),
        (b"{}", "application/json", false),
        (b"page", "text/html", false),
    ] {
        let cases = [MockExchange::new(
            expected,
            ResponseFixture::success(ok(FixtureBody::new(payload))).with_content_type(media),
        )];
        for mode in 0..3 {
            let client = cx.client::<GetServerUserData>(&cases);
            let mut body = [0; 256];
            let mut headers = [0; 1024];
            let reply = match mode {
                0 => client.read_blocking(&request, cx.intent, WALL, &mut body, &mut headers),
                1 => send(client.read_async(&request, cx.intent, WALL, &mut body, &mut headers)),
                _ => ready(client.read_local_async(
                    &request,
                    cx.intent,
                    WALL,
                    &mut body,
                    &mut headers,
                )),
            };
            assert!(client.transport.is_complete());
            assert!(body.iter().chain(&headers).all(|n| *n == 0));
            if valid {
                let reply = ok(reply);
                assert!(reply.data().is_err());
                assert_eq!(format!("{reply:?}"), "ControlResponse([redacted])");
                reply.with_user_data(|bytes| assert!(bytes == payload))?;
                verified::<GetServerUserData>(mode);
            } else {
                assert!(reply.is_err());
            }
        }
    }
    Ok(())
}

#[test]
fn raw_patch_replaces_exactly_one_key_and_never_implicitly_replays() -> Result<()> {
    use instance::v1::api::SetServerUserData as Set;
    let review = ComputeIntent::for_operation::<Set>(project(), Zone::FrPar1, &[ID, "cloud-init"]);
    let replacement = review.effects(&[ComputeEffect::Replace]);
    let cx = Case {
        intent: scoped().intent.compute(&replacement),
        ..scoped()
    };
    let req = Set::request(ID, "cloud-init", b"data")?;
    scoped().rejects(&req, ContractError::Intent);
    Case {
        intent: Intent::default().compute(&replacement),
        ..cx
    }
    .rejects(&req, ContractError::Intent);
    Case {
        intent: scoped().intent.compute(&review),
        ..cx
    }
    .rejects(&req, ContractError::Intent);
    cx.rejects(&Set::request(ID, "other", b"data")?, ContractError::Intent);
    cx.rejects(
        &Set::request(PROJECT, "cloud-init", b"data")?,
        ContractError::Intent,
    );
    let path = format!("/instance/v1/zones/fr-par-1/servers/{ID}/user_data/cloud-init");
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ok(ContentType::new("text/plain"))),
    ];
    for payload in [
        b"".as_slice(),
        b"\x00\xff#cloud-config\n",
        b"{\"raw\":true}",
    ] {
        let request = Set::request(ID, "cloud-init", payload)?;
        let expected = ExpectedRequest::new(Method::Patch, ok(RequestTarget::new(&path)))
            .with_body(payload)
            .with_headers(ok(RequestHeaders::new(&headers)));
        let response = ok(ResponseFixture::success_at(
            StatusCode::NO_CONTENT,
            ok(FixtureBody::new(b"")),
        ));
        let cases = [MockExchange::new(expected, response)];
        for mode in 0..3 {
            let client = cx.client::<Set>(&cases);
            let prepared = client.prepare(&request, cx.intent)?;
            ok(prepared.inspect(|method, target, body| {
                assert_eq!(method, Method::Patch);
                assert_eq!(target, path);
                assert!(body == Some(payload));
            }));
            let mut plans = PlanStorage::new();
            assert!(
                prepared
                    .review(decision(Risk::Mutation), &mut plans)
                    .is_err()
            );
            let mut approval = ok(prepared.review(decision(Risk::Destructive), &mut plans));
            let mut permit = ok(approval.authorize(CLOCK()));
            let mut body = [0; 512];
            let mut head = [0; 1024];
            let reply = ok(match mode {
                0 => permit.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head),
                1 => send(permit.execute_async(&client, &CLOCK, WALL, &mut body, &mut head)),
                _ => ready(permit.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head)),
            });
            assert_eq!(reply.metadata().status, StatusCode::NO_CONTENT);
            assert!(reply.data().is_err());
            assert!(
                permit
                    .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
                    .is_err()
            );
            assert!(client.transport.is_complete());
            assert!(body.iter().chain(&head).all(|n| *n == 0));
            verified::<Set>(mode);
        }
    }
    Ok(())
}
