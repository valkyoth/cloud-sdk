use super::*;
use crate::endpoint::{ControlPlane, EndpointError};
use crate::identity::{AccountScope, ApiVersion, Locality, LocalityPolicy, Zone};
use cloud_sdk::authentication::ScopeValue;

#[test]
fn operation_identity_target_account_policy_and_families_must_agree() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let mut plan = Plan::get(&mut audience);
    let token = plan.snapshot(bearer());
    let auth = || TransferAuth::registry_bearer(&token);
    let bound = plan.bound;
    let stream = plan.stream;
    let check = |prepared| DataTransfer::new(bound, prepared, stream, auth()).err();
    assert_eq!(check(plan.operation(false)), Some(DataError::Operation));
    assert_eq!(
        check(plan.operation(true).with_required_authorization_evidence()),
        Some(DataError::Operation)
    );
    assert_eq!(
        DataTransfer::new(
            bound,
            plan.operation(true),
            stream,
            TransferAuth::generative(&token)
        )
        .err(),
        Some(DataError::Family)
    );
    let product = plan.snapshot(product());
    assert_eq!(
        DataTransfer::new(
            bound,
            plan.operation(true),
            stream,
            TransferAuth::cockpit(&product, CockpitAuth::Token)
        )
        .err(),
        Some(DataError::Family)
    );
    plan.wire = TransportRequest::new(
        Method::Get,
        ok(RequestTarget::new("/v2/test/image/blobs/another")),
    );
    assert_eq!(check(plan.operation(true)), Some(DataError::Operation));
    plan.wire = TransportRequest::new(Method::Get, bound.target());
    let destination = bound.destination();
    let original = plan.service;
    for service in [
        ProviderService::new(
            ok(cloud_sdk::ProviderId::new("other")),
            destination.service(),
            destination.policy(),
        ),
        ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            cloud_sdk::service_id!("other"),
            destination.policy(),
        ),
        ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            EndpointPolicy::fixed(destination.identity()),
        ),
    ] {
        plan.service = service;
        assert_eq!(check(plan.operation(true)), Some(DataError::Operation));
    }
    plan.service = original;
    plan.authentication = plan
        .scope
        .with_organization(ok(ScopeValue::new(OTHER)))
        .authentication_policy();
    assert_eq!(check(plan.operation(true)), Some(DataError::Operation));
    let zone = Zone::FrPar1;
    let control = ok(ControlPlane::new(
        cloud_sdk::service_id!("instance"),
        ApiVersion::V1,
        Locality::Zonal(zone),
        LocalityPolicy::Zones(&[zone]),
    ));
    let destination = ok(Destination::control(
        control,
        AccountScope::Project(project()),
    ));
    let mut other = [0; MAX_SCOPE_VALUE_BYTES];
    let control = Plan::new(
        destination,
        &mut other,
        "/instance/v1/zones/fr-par-1/servers",
        Method::Get,
        &[],
        &[],
    );
    assert_eq!(
        DataTransfer::new(control.bound, control.operation(true), stream, auth()).err(),
        Some(DataError::Operation)
    );
}

#[test]
fn invalid_stream_shapes_fail_before_any_dispatch() {
    use StreamFraming::{Declared, ExecutorOwned};
    use StreamKind::{CallerCancelledEvent, FiniteDownload, FiniteUpload};
    use StreamSinkMode::{Direct, Transactional};
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let fields = headers();
    let mut plan = Plan::new(
        registry(),
        &mut audience,
        PATH,
        Method::Put,
        &fields,
        b"data",
    );
    let token = plan.snapshot(bearer());
    let streaming =
        |kind, framing, mode| ok(StreamPolicy::new(kind, framing, mode, plan.stream.limits()));
    let check = |request, policy| {
        DataTransfer::new(
            plan.bound,
            request,
            policy,
            TransferAuth::registry_bearer(&token),
        )
        .err()
    };
    for stream in [
        streaming(FiniteUpload, ExecutorOwned, Direct),
        streaming(FiniteUpload, Declared(0), Direct),
        streaming(FiniteUpload, Declared(1), Direct),
        streaming(FiniteUpload, Declared(4), Transactional),
        streaming(FiniteDownload, Declared(4), Transactional),
        streaming(CallerCancelledEvent, ExecutorOwned, Transactional),
    ] {
        assert_eq!(check(plan.operation(true), stream), Some(DataError::Stream));
    }
    plan.wire = TransportRequest::new(Method::Put, plan.bound.target());
    assert_eq!(
        check(plan.operation(true), plan.stream),
        Some(DataError::Stream)
    );
    let download = streaming(FiniteDownload, Declared(4), Transactional);
    plan.wire = TransportRequest::new(Method::Get, plan.bound.target()).with_body(b"data");
    assert_eq!(
        check(plan.operation(true), download),
        Some(DataError::Stream)
    );
    let range = [ok(RequestHeader::new("Range", "bytes=0-3"))];
    plan.wire = plan
        .wire
        .with_body(&[])
        .with_headers(ok(RequestHeaders::new(&range)));
    assert_eq!(
        check(plan.operation(true), download),
        Some(DataError::Stream)
    );
    plan.wire = plan.wire.with_headers(RequestHeaders::EMPTY);
    let media = ContentTypePolicy::Required(&[MediaType::JSON]);
    plan.response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        media,
        ResponseBodyPolicy::Required,
        1024,
    ));
    assert_eq!(
        check(plan.operation(true), download),
        Some(DataError::Stream)
    );
    let media = ContentTypePolicy::Optional(&[MediaType::JSON]);
    plan.response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        media,
        ResponseBodyPolicy::Required,
        1024,
    ));
    assert!(check(plan.operation(true), download).is_none());
    for framing in [Declared(0), ExecutorOwned] {
        assert_eq!(
            check(
                plan.operation(true),
                streaming(FiniteDownload, framing, Transactional)
            ),
            Some(DataError::Stream)
        );
    }
    plan.response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        media,
        ResponseBodyPolicy::Required,
        1,
    ));
    assert_eq!(
        check(plan.operation(true), download),
        Some(DataError::Stream)
    );
    plan.response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Forbidden,
        ResponseBodyPolicy::Forbidden,
        0,
    ));
    assert_eq!(
        check(plan.operation(true), download),
        Some(DataError::Stream)
    );
}

#[test]
fn downloads_reject_required_metadata_and_non_200_status_policies() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let mut plan = Plan::get(&mut audience);
    let snapshot = plan.snapshot(bearer());
    let check = |operation| {
        DataTransfer::new(
            plan.bound,
            operation,
            plan.stream,
            TransferAuth::registry_bearer(&snapshot),
        )
        .err()
    };
    for (limit, media) in [
        (0, ResponseMediaPolicy::Forbidden),
        (1024, ResponseMediaPolicy::Required(&[MediaType::JSON])),
    ] {
        let raw = ok(RawResponsePolicy::new(
            limit,
            0,
            media,
            ResponseMediaPolicy::Forbidden,
            &[],
            0,
        ));
        let prepared = ok(PreparedRequest::new(
            plan.wire,
            plan.service,
            plan.operation(true).metadata(),
            plan.response,
            plan.authentication,
            raw,
            RequestBodySensitivity::Sensitive,
        ))
        .with_operation_id(ok(OperationId::new("fixture_transfer")));
        assert_eq!(check(prepared), Some(DataError::Stream));
    }
    plan.response = ok(ResponsePolicy::new(
        &[StatusCode::CREATED],
        ContentTypePolicy::Optional(&[MediaType::JSON]),
        ResponseBodyPolicy::Optional,
        1024,
    ));
    assert_eq!(check(plan.operation(true)), Some(DataError::Stream));
}

#[test]
fn diagnostics_and_accessors_do_not_expose_wire_values_or_nested_errors() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let token = plan.snapshot(bearer());
    let auth = TransferAuth::registry_bearer(&token);
    let debug = alloc::format!("{auth:?}");
    let call = plan.call(auth);
    assert_eq!(call.bound(), plan.bound);
    assert_eq!(call.policy(), plan.stream);
    let nested = TransferFailure::Execution("fixture payload");
    let debug = alloc::format!("{debug} {call:?} {nested:?} {nested}");
    for private in [PROJECT, PATH, "fixture", "rg.fr-par", BEARER] {
        assert!(!debug.contains(private));
    }
    for cause in [
        DataError::Endpoint(EndpointError::DestinationMismatch),
        DataError::Operation,
        DataError::Family,
        DataError::Field,
        DataError::Stream,
        DataError::Credential(CredentialError::Expired),
        DataError::Encoding,
        DataError::Transport(TransferError::InvalidPolicy),
        #[cfg(feature = "sigv4")]
        DataError::Signing(crate::signing::SigningError::Limit),
    ] {
        let failure = TransferFailure::<()>::Admission(cause);
        assert!(alloc::format!("{failure}").starts_with("Scaleway"));
    }
}
