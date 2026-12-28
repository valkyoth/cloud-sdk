use super::*;
use crate::control::execute::{Delivery, ErrorKind, Resolution};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

#[test]
fn stale_or_unchecked_prerequisites_and_spent_permits_are_rejected() -> Result<()> {
    let current = observed_ip(&allocation())?;
    let request = ReleaseIP::request(IP_ID)?;
    let case = approve(VpcChange::ReleaseIp(&request, &current));
    let client = case.client::<ReleaseIP>(&[]);
    let prepared = client.prepare(&request, case.intent)?;
    let mut storage = PlanStorage::new();
    for state in [
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
        RemoteState::NoChange,
    ] {
        let mut confirm = decision(Risk::Destructive);
        if let Decision::Confirm { remote, .. } = &mut confirm {
            *remote = state;
        }
        assert!(prepared.review(confirm, &mut storage).is_err());
    }
    let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
    assert!(plan.authorize(PermitTimestamp::from_seconds(10)).is_err());
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn cancellation_spends_a_batch_without_blind_replay() -> Result<()> {
    let current = observed_ip(&allocation())?;
    let request = ReleaseIPSet::request(&[IP_ID])?;
    let records = [&current];
    let case = approve(VpcChange::ReleaseSet(&request, &records));
    for local in [false, true] {
        let client = case.client::<ReleaseIPSet>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
        let mut dispatch = ok(plan.authorize(CLOCK()));
        let mut body = [1; 128];
        let mut headers = [1; 128];
        if local {
            drop(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            dispatch.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(dispatch.reconcile(Resolution::Partial));
        assert_eq!(
            dispatch.delivery(),
            Delivery::Reconciled(Resolution::Partial)
        );
        assert!(
            dispatch
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn response_must_preserve_prior_route_and_implicit_ip_associations() -> Result<()> {
    let vpc = observed_vpc(&vpc())?;
    let old = observed_route(&route())?;
    let edit = UpdateRoute::request(ROUTE)?.with(UpdateRoute::DESCRIPTION, "new")?;
    let reviewed = approve(VpcChange::UpdateRoute(&edit, &vpc, &old, false));
    let payload = r#"{"description":"new"}"#;
    let edited = route().replace(r#""type""#, r#""description":"new","type""#);
    for changed in [
        edited.replace(VPC_ID, PEER),
        edited.replace(NIC, PEER),
        edited.replace("10.8.0.0/16", "0.0.0.0/0"),
    ] {
        failed(
            reviewed,
            &edit,
            Method::Patch,
            &format!("{V}/routes/{ROUTE}"),
            payload,
            &changed,
            false,
        )?;
    }
    let old = observed_ip(&attached())?;
    let remove =
        CustomResource::object()?.with(CustomResource::MAC_ADDRESS, "02:00:00:00:00:ab")?;
    let req = DetachIP::request(IP_ID, &remove)?;
    for response in [
        allocation().replace("10.0.0.7", "10.0.0.8"),
        allocation().replace(PN, PEER),
        attached(),
    ] {
        failed(
            approve(VpcChange::DetachIp(&req, &old)),
            &req,
            Method::Post,
            &format!("{I}/{IP_ID}/detach"),
            r#"{"resource":{"mac_address":"02:00:00:00:00:ab"}}"#,
            &response,
            false,
        )?;
    }
    let pn = observed_network(&network())?;
    let source = SourceInput::object()?.with(SourceInput::PRIVATE_NETWORK_ID, PN)?;
    let automatic = BookIP::request(PROJECT, &source)?;
    failed(
        approve(VpcChange::BookIp(&automatic, &pn)),
        &automatic,
        Method::Post,
        I,
        &format!(r#"{{"project_id":"{PROJECT}","source":{{"private_network_id":"{PN}"}}}}"#),
        &allocation().replace("10.0.0.7", "10.0.1.1"),
        false,
    )
}

#[test]
fn missing_sensitive_opt_in_is_independent_of_review() -> Result<()> {
    let req = SetAcl::request(VPC_ID, &[], false, "drop")?;
    let change = VpcChange::ReplaceAcl(&req, false, false);
    let intent = Intent::default().vpc_change(project(), Region::FrPar, change);
    Case { intent, ..cx() }.rejects(&req, ContractError::Intent);
    let client = cx().client::<SetAcl>(&[]);
    let _ = client.prepare(&req, intent.sensitive())?;
    assert!(core::mem::size_of::<VpcChange<'_>>() <= 64);
    Ok(())
}

#[test]
fn no_retry_on_address_exhaustion_or_substituted_address() -> Result<()> {
    let pn = observed_network(&network())?;
    let source = SourceInput::object()?.with(SourceInput::PRIVATE_NETWORK_ID, PN)?;
    let req = BookIP::request(PROJECT, &source)?.with(BookIP::ADDRESS, "10.0.0.7")?;
    let case = approve(VpcChange::BookIp(&req, &pn));
    let payload = format!(
        r#"{{"project_id":"{PROJECT}","source":{{"private_network_id":"{PN}"}},"address":"10.0.0.7"}}"#
    );
    failed(
        case,
        &req,
        Method::Post,
        I,
        &payload,
        r#"{"type":"out_of_stock","message":"no free address"}"#,
        true,
    )?;
    failed(
        case,
        &req,
        Method::Post,
        I,
        &payload,
        &allocation().replace("10.0.0.7", "10.0.0.8"),
        false,
    )?;
    failed(
        case,
        &req,
        Method::Post,
        I,
        &payload,
        &allocation().replace(PN, PEER),
        false,
    )?;
    failed(case, &req, Method::Post, I, &payload, &attached(), false)
}

#[test]
fn failed_effect_echo_after_success_is_not_proof_of_non_application() -> Result<()> {
    let acl = SetAcl::request(VPC_ID, &[], false, "drop")?;
    failed(
        approve(VpcChange::ReplaceAcl(&acl, false, false)),
        &acl,
        Method::Put,
        &format!("{V}/vpcs/{VPC_ID}/acl-rules"),
        r#"{"rules":[],"is_ipv6":false,"default_policy":"drop"}"#,
        r#"{"rules":[],"default_policy":"accept"}"#,
        false,
    )?;
    let update = UpdateVPC::request(VPC_ID)?.with(UpdateVPC::NAME, "new")?;
    failed(
        approve(VpcChange::UpdateVpc(&update)),
        &update,
        Method::Patch,
        &format!("{V}/vpcs/{VPC_ID}"),
        r#"{"name":"new"}"#,
        &vpc(),
        false,
    )?;
    let replace = SetPrivateNetworksObjectStoragePrivateAccess::request(VPC_ID, &[PN])?;
    failed(
        approve(VpcChange::ReplaceAccess(&replace)),
        &replace,
        Method::Put,
        &format!("{V}/object-storage-private-access/{VPC_ID}/private-networks"),
        &format!(r#"{{"private_network_ids":["{PN}"]}}"#),
        &format!(r#"{{"vpc_id":"{VPC_ID}","private_network_ids":["{PN}","{PEER}"]}}"#),
        false,
    )
}

fn failed<O: Operation>(
    case: Case<'_>,
    req: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: &str,
    response: &str,
    exhausted: bool,
) -> Result<()> {
    let request_headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let request = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&request_headers)));
    let body = ok(FixtureBody::new(response.as_bytes()));
    let fixture = if exhausted {
        ok(ResponseFixture::error(
            StatusCode::new(409).ok_or(ContractError::Value)?,
            body,
        ))
    } else {
        ResponseFixture::success(body)
    };
    let cases = [MockExchange::new(
        request,
        fixture.with_content_type("application/json"),
    )];
    for mode in 0..3 {
        let client = case.client::<O>(&cases);
        let prepared = client.prepare(req, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut dispatch = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let result = match mode {
            0 => dispatch.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => {
                ready(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers))
            }
        };
        let error = result.err().ok_or(ContractError::Missing)?;
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        if exhausted {
            let CallError::Execute(e) = error else {
                return Err(ContractError::Value);
            };
            assert_eq!(
                e.provider().and_then(|p| p.kind()),
                Some(ErrorKind::OutOfStock)
            );
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::ResponseStarted)
            );
        } else {
            assert!(matches!(error, CallError::Decode(_)));
            assert_eq!(dispatch.delivery(), Delivery::Checked);
        }
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(
            dispatch
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}
