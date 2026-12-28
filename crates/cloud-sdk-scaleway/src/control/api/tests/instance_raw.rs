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
