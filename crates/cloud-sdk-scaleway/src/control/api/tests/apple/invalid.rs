use super::*;
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

// Exercise the success decoder after an accepted write. The independent
// provider result is untrusted, even with an exact request fixture and 200.
pub(super) fn bad_change<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    data: &str,
    reply: &str,
) -> Result<()> {
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(data.as_bytes())
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let prepared = client.prepare(request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let result = match mode {
            0 => run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        let Err(error @ CallError::Decode(_)) = result else {
            return Err(ContractError::Combination);
        };
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert!(body.iter().chain(&headers).all(|n| *n == 0));
        assert!(client.transport.is_complete());
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn successful_http_is_not_proof_of_price_or_installation() -> Result<()> {
    let typ = offer()?;
    let order = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?);
    let request = CreateServer::request("studio", PROJECT, "M2-M")?;
    let body = format!(r#"{{"name":"studio","project_id":"{PROJECT}","type":"M2-M"}}"#);
    for changed in [
        server().replace(PROJECT, OTHER),
        server().replace("studio", "other"),
        server().replace("M2-M", "M1-M"),
        server().replace("duration_24h", "renewed_monthly"),
        server().replace("1000000000", "2000000000"),
        server().replace(END, "2026-03-02T03:04:05.010000001Z"),
        server().replace(OS_ID, OTHER),
        server().replace(r#""is_beta":false"#, r#""is_beta":true"#),
        server().replace(r#""kext_enabled":false"#, r#""kext_enabled":true"#),
    ] {
        bad_change(
            approved(&order),
            &request,
            Method::Post,
            &format!("{BASE}/servers"),
            &body,
            &changed,
        )?;
    }
    let old = read_server(&server())?;
    let evidence = review::<RebootServer>(&[ID])
        .server(&old)
        .effects(&[Reboot]);
    for changed in [
        server().replace(ID, OTHER),
        server().replace(OS_ID, OTHER),
        server().replace(END, "2026-03-28T03:04:05Z"),
        server().replace("duration_24h", "renewed_monthly"),
        server().replace("1000000000", "2000000000"),
    ] {
        bad_change(
            approved(&evidence),
            &RebootServer::request(ID)?,
            Method::Post,
            &format!("{BASE}/servers/{ID}/reboot"),
            "{}",
            &changed,
        )?;
    }
    Ok(())
}

#[test]
fn batch_success_is_bijective_over_requested_names_and_distinct_machines() -> Result<()> {
    use BatchCreateServersRequestBatchInnerCreateServerRequest as Machine;
    let typ = offer()?;
    let one = Machine::object()?.with(Machine::NAME, "studio")?;
    let two = Machine::object()?.with(Machine::NAME, "other")?;
    let machines = [&one, &two];
    let request = BatchCreateServers::request(PROJECT, "M2-M", &machines)?;
    let lease = AppleLease::new(
        &typ,
        AppleCommitment::Day,
        Duration::new(86400, 0)?,
        BPS,
        2,
        price(50, 0),
    )?;
    let evidence = review::<BatchCreateServers>(&[])
        .names(&["studio", "other"])
        .lease(lease);
    let body = format!(
        r#"{{"project_id":"{PROJECT}","type":"M2-M","requests":[{{"name":"studio"}},{{"name":"other"}}]}}"#
    );
    let first = server();
    for suffix in [
        String::new(),
        format!(",{}", server().replace(ID, OTHER)),
        format!(",{}", server().replace("studio", "other")),
        format!(
            ",{}",
            server().replace("studio", "unrequested").replace(ID, OTHER)
        ),
    ] {
        bad_change(
            approved(&evidence),
            &request,
            Method::Post,
            &format!("{BASE}/batch-create-servers"),
            &body,
            &format!(r#"{{"servers":[{first}{suffix}]}}"#),
        )?;
    }
    Ok(())
}

#[test]
fn scoped_reads_do_not_widen_and_pages_are_bounded() -> Result<()> {
    assert!(GetServer::route(Locality::Zonal(Zone::FrPar1)).is_err());
    assert!(GetServer::route(Locality::Global).is_err());
    assert!(GetServerPrivateNetwork::route(Locality::Zonal(Zone::NlAms1)).is_err());
    case().rejects(&GetServer::request("server")?, ContractError::Value);
    case().rejects(&ListServers::request()?, ContractError::Scope);
    case().rejects(
        &ListServers::request()?.with(ListServers::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    case().rejects(
        &ListRunners::request()?.with(ListRunners::PROJECT_ID, OTHER)?,
        ContractError::Scope,
    );
    case().rejects(
        &ListOS::request()?.with(ListOS::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    case().rejects(
        &ListOS::request()?.with(ListOS::PAGE, 0)?,
        ContractError::Value,
    );
    Case {
        account: org(),
        ..case()
    }
    .rejects(&GetServer::request(ID)?, ContractError::Scope);
    let list = ListServers::request()?.with(ListServers::PROJECT_ID, PROJECT)?;
    let path = format!("{BASE}/servers?project_id={PROJECT}");
    for data in [
        format!(
            r#"{{"servers":[{}],"total_count":1}}"#,
            server().replace(PROJECT, OTHER)
        ),
        format!(
            r#"{{"servers":[{},{}],"total_count":2}}"#,
            server(),
            server()
        ),
        format!(r#"{{"servers":[{}],"total_count":0}}"#, server()),
        String::from(r#"{"servers":[]}"#),
    ] {
        case().rejects_body(&list, &path, &data);
    }
    Ok(())
}

#[test]
fn remote_access_and_identity_are_checked_each_time_including_address_changes() -> Result<()> {
    let path = format!("{BASE}/servers/{ID}");
    let request = GetServer::request(ID)?;
    for invalid in [
        server().replace(ID,OTHER),server().replace(ORG,OTHER),server().replace(PROJECT,OTHER),
        server().replace("fr-par-3","fr-par-1"),
        server().replace(r#""status":"ready""#,&format!(r#""status":"ready","srn":"srn://apple-silicon.scw.eu/zones/fr-par-3/servers/{OTHER}""#)),
        server().replace("03:05:10Z","03:04:05Z"),server().replace(END,NOW),
        server().replace("vnc://","https://"),server().replace("@192.0.2.1","@192.0.2.2"),
        server().replace("1:5900","1:5901"),server().replace("1:5900","1:5900/extra"),
        server().replace("5900","65536"),server().replace("192.0.2.1","0.0.0.0"),
        server().replace("example",r#"bad\ntext"#),server().replace("1000000000","0"),
        server().replace(r#""id":"333"#,r#""id":"duplicate","id":"333"#),
    ]{
        case().rejects_body(&request,&path,&invalid);
    }
    let old = read_server(&server())?;
    let new = read_server(&server().replace("192.0.2.1", "192.0.2.2"))?;
    assert!(
        old.data()?
            .get(Server::IP)?
            .required()?
            .inspect(|s| s == "192.0.2.1")?
    );
    assert!(
        new.data()?
            .get(Server::IP)?
            .required()?
            .inspect(|s| s == "192.0.2.2")?
    );
    Ok(())
}

#[test]
fn malformed_offers_images_and_mismatched_filters_are_rejected() -> Result<()> {
    let typ = GetServerType::request("M2-M")?;
    let path = format!("{BASE}/server-type/M2-M");
    for invalid in [
        offer_json().replace("86400s", "0s"),
        offer_json().replace("M2-M", "M1-M"),
        offer_json().replace("2000000000", "1000000000"),
        offer_json().replace("2000000000", "1000"),
        offer_json().replace("fr-par-3", "fr-par-1"),
        offer_json().replace("16000000000", "0"),
        offer_json().replace(&os(), &os().replace("M2-M", "M1-M")),
    ] {
        case().rejects_body(&typ, &path, &invalid);
    }
    for invalid in [
        os().replace(OS_ID, OTHER),
        os().replace("fr-par-3", "fr-par-1"),
        os().replace(OS_ID, "Bad ID"),
    ] {
        case().rejects_body(
            &GetOS::request(OS_ID)?,
            &format!("{BASE}/os/{OS_ID}"),
            &invalid,
        );
    }
    let list = ListOS::request()?.with(ListOS::SERVER_TYPE, "M2-M")?;
    let path = format!("{BASE}/os?server_type=M2-M");
    let wrong = os().replace("M2-M", "M1-M").replace(
        r#""supported_server_types""#,
        r#""compatible_server_types":["M2-M"],"supported_server_types""#,
    );
    case().rejects_body(
        &list,
        &path,
        &format!(r#"{{"os":[{wrong}],"total_count":1}}"#),
    );
    let state =
        format!(r#"{{"id":"{OTHER}","zone":"fr-par-3","status":"processing","is_healthy":true}}"#);
    case().rejects_body(
        &GetConnectivityDiagnostic::request(OTHER)?,
        &format!("{BASE}/connectivity-diagnostics/{OTHER}"),
        &state,
    );
    Ok(())
}
