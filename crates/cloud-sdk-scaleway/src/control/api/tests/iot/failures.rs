use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::DeliveryPhase;

pub(super) fn checked<O: Operation>(
    case: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: &str,
    reply: &str,
    check: Option<fn(ControlResponse<O>)>,
) -> Result<()> {
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expectation = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expectation, received)];
    for mode in 0..3 {
        let client = case.client::<O>(&cases);
        let prepared = client.prepare(request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut permit = ok(plan.authorize(CLOCK()));
        let mut body = [0x55; 4096];
        let mut head = [0x55; 1024];
        let result = match mode {
            0 => permit.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head),
            1 => send(permit.execute_async(&client, &CLOCK, WALL, &mut body, &mut head)),
            _ => ready(permit.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head)),
        };
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        if let Some(inspect) = check {
            inspect(ok(result));
        } else {
            assert!(matches!(result, Err(CallError::Decode(_))));
            let redacted = format!("{result:?}");
            for private in ["meter", "RklYVFVSRQ==", "secret-fixture", HUB, DEVICE] {
                assert!(!redacted.contains(private));
            }
        }
        assert!(
            permit
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn issuance_and_malformed_replies_clear_storage_and_never_replay() -> Result<()> {
    let source = devices::item();
    let result = read_device(&source)?;
    let before = result.data()?;
    let r =
        review::<RenewDeviceCertificate>(Action::RenewDevice(&before), Credentials::RotateDevice);
    let response = devices::issuance();
    let request = RenewDeviceCertificate::request(DEVICE)?;
    let path = format!("{BASE}/devices/{DEVICE}/renew-certificate");
    checked(
        cx(&r),
        &request,
        Method::Post,
        &path,
        "{}",
        &response,
        Some(|value| {
            let mut entered = false;
            assert_eq!(
                value.with_device_identity(id(HUB), id(OTHER), |_, _, _| entered = true),
                Err(ContractError::Scope)
            );
            assert!(!entered);
        }),
    )?;
    for bad in [
        response.replace(KEY_JSON, "null"),
        response.replace(KEY_JSON, CRT_JSON),
        response.replace("RklYVFVSRQ==", "RklYVFVSRQ==\\nQUJD"),
        response.replace("meter", "swapped"),
        response.replace("\"device\"", &format!(r#""hub_id":"{OTHER}","device""#)),
        response.replace(
            "\"certificate\"",
            &format!(r#""device_id":"{OTHER}","certificate""#),
        ),
        response.replace(HUB, OTHER),
        response.replace("allow_insecure\":false", "allow_insecure\":true"),
        response.replace("accept", "reject"),
        response.replace("\"key\":", r#""key":"secret-fixture","key":"#),
    ] {
        checked(cx(&r), &request, Method::Post, &path, "{}", &bad, None)?;
    }
    let issue = Action::Bridge {
        name: "bridge",
        kind: "rest",
        prefix: Prefix::Limited("south/"),
        existing: 0,
    };
    let r = review::<CreateNetwork>(issue, Credentials::IssueNetwork);
    let request = CreateNetwork::request("bridge", "rest", HUB, "south/")?;
    let payload =
        format!(r#"{{"name":"bridge","type":"rest","hub_id":"{HUB}","topic_prefix":"south/"}}"#);
    for suffix in ["", r#","secret":"""#, r#","secret":"bad\nvalue""#] {
        let bad = format!(r#"{{"network":{}{suffix}}}"#, networks::network());
        checked(
            cx(&r),
            &request,
            Method::Post,
            &format!("{BASE}/networks"),
            &payload,
            &bad,
            None,
        )?;
    }
    Ok(())
}

#[test]
fn no_reactivation_while_rotating_or_changing_hub_settings() -> Result<()> {
    let source = devices::item().replace("enabled", "disabled");
    let result = read_device(&source)?;
    let before = result.data()?;
    let r =
        review::<RenewDeviceCertificate>(Action::RenewDevice(&before), Credentials::RotateDevice);
    checked(
        cx(&r),
        &RenewDeviceCertificate::request(DEVICE)?,
        Method::Post,
        &format!("{BASE}/devices/{DEVICE}/renew-certificate"),
        "{}",
        &devices::issuance(),
        None,
    )?;
    let current = hub()
        .replace("ready", "disabled")
        .replace("enabled\":true", "enabled\":false")
        .replace("count\":2", "count\":0");
    let result = read_hub(&current)?;
    let before = result.data()?;
    let settings = HubSettings {
        name: "updated",
        plan: "plan_dedicated",
        prefix: "$SCW/events",
        disable_events: false,
        provision: false,
    };
    let r = approved::<UpdateHub>(Action::ChangeHub {
        before: &before,
        settings: &settings,
    });
    checked(
        cx(&r),
        &UpdateHub::request(HUB)?.with(UpdateHub::NAME, "updated")?,
        Method::Patch,
        &format!("{BASE}/hubs/{HUB}"),
        r#"{"name":"updated"}"#,
        &hub().replace("sensors", "updated"),
        None,
    )?;
    Ok(())
}

#[test]
fn dropped_rotation_is_uncertain_not_an_invitation_to_retry() -> Result<()> {
    let source = devices::item();
    let result = read_device(&source)?;
    let before = result.data()?;
    let r =
        review::<RenewDeviceCertificate>(Action::RenewDevice(&before), Credentials::RotateDevice);
    let case = cx(&r);
    let req = RenewDeviceCertificate::request(DEVICE)?;
    let client = case.client::<RenewDeviceCertificate>(&[]);
    let prepared = client.prepare(&req, case.intent)?;
    let mut storage = PlanStorage::new();
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
    let mut permit = ok(plan.authorize(CLOCK()));
    let mut body = [1; 512];
    let mut headers = [1; 512];
    drop(permit.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
    assert_eq!(
        permit.delivery(),
        Delivery::Failed(DeliveryPhase::PossiblySent)
    );
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    ok(permit.reconcile(Resolution::Partial));
    assert!(
        permit
            .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
            .is_err()
    );
    Ok(())
}
