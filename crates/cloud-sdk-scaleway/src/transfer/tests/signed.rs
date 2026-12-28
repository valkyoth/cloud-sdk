use super::*;
use crate::{
    credentials::AccessKeyPair,
    endpoint::S3Address,
    identity::BucketName,
    signing::{SigningError, StreamingVariant, WireHead},
};
use cloud_sdk::authentication::UnixTime;

const UTC: UnixTime = UnixTime::from_seconds(1_369_353_600);

fn s3(host: &mut [u8]) -> Destination<'_> {
    let style = S3Address::VirtualHosted(ok(BucketName::new("examplebucket")));
    ok(Destination::s3(project(), Region::FrPar, style, host))
}

fn keys() -> AccessKeyPair {
    let mut access = *b"PUBLIC-EXAMPLE";
    let mut secret = *b"local-fixture";
    ok(AccessKeyPair::from_mut_bytes(&mut access, &mut secret))
}

#[test]
fn wrong_signature_method_or_bound_target_never_opens() {
    use crate::transfer::wire::Proof;
    let mut host = [0; 253];
    let destination = s3(&mut host);
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let mut plan = Plan::new(destination, &mut audience, "/first", Method::Get, &[], &[]);
    let snapshot = plan.snapshot(keys());
    let auth = TransferAuth::sigv4_stream(&snapshot, UTC, StreamingVariant::Signed, 8192);
    assert_eq!(
        DataTransfer::new(plan.bound, plan.operation(true), plan.stream, auth).err(),
        Some(DataError::Family)
    );
    let mut lease = ok(snapshot.reserve_dispatch(plan.scope, NOW));
    let signed = ok(lease.sign(plan.operation(true), NOW, UTC));
    let mut proof = Proof::Signed(signed, UTC);
    plan.bound = ok(destination.bind(ok(RequestTarget::new("/second"))));
    plan.wire = TransportRequest::new(Method::Get, plan.bound.target());
    let call = plan.call(TransferAuth::sigv4(&snapshot, UTC));
    let client = Probe::new(&plan, BEARER);
    let mut fields = alloc::vec::Vec::new();
    assert_eq!(
        proof.open(&call, &client, &mut fields).err(),
        Some(DataError::Operation)
    );
    assert_eq!(client.calls(), 0);
    lease.complete();
}

fn probe<'a>(plan: &Plan<'a>, head: WireHead<'a>) -> Probe<'a> {
    let value = head
        .headers()
        .iter()
        .find(|h| h.name() == "authorization")
        .unwrap_or_else(|| unreachable!())
        .value();
    let mut probe = Probe::new(plan, value);
    probe.signed = head.headers();
    probe
}

#[test]
fn prepared_signature_and_source_match_original_service_request_in_all_modes() {
    let mut host = [0; 253];
    for (destination, path) in [
        (s3(&mut host), "/item%20key?partNumber=1&uploadId=fixture"),
        (ok(Destination::sqs(project(), Region::FrPar)), "/"),
        (ok(Destination::sns(project(), Region::NlAms)), "/"),
    ] {
        for method in [Method::Get, Method::Post] {
            let body = if method == Method::Get {
                &[][..]
            } else {
                b"data"
            };
            let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
            let fields = headers();
            let plan = Plan::new(destination, &mut audience, path, method, &fields, body);
            let snapshot = plan.snapshot(keys());
            let mut lease = ok(snapshot.reserve_dispatch(plan.scope, NOW));
            let signed = ok(lease.sign(plan.operation(true), NOW, UTC));
            let (head, original) = ok(signed.open(destination.identity(), UTC));
            assert_eq!(original, body);
            let client = probe(&plan, head);
            lease.complete();
            exercise(&plan, &client, || TransferAuth::sigv4(&snapshot, UTC));
        }
    }
}

#[test]
fn both_signed_stream_profiles_are_emitted_exactly_and_with_encoded_framing() {
    let mut host = [0; 253];
    let destination = s3(&mut host);
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let fields = headers();
    let plan = Plan::new(
        destination,
        &mut audience,
        "/key",
        Method::Put,
        &fields,
        b"data",
    );
    let snapshot = plan.snapshot(keys());
    for variant in [
        StreamingVariant::Signed,
        StreamingVariant::SignedSha256Trailer,
    ] {
        let mut lease = ok(snapshot.reserve_dispatch(plan.scope, NOW));
        let mut signed = ok(lease.sign_stream(plan.operation(true), NOW, UTC, variant, 8192));
        let encoded = signed.encoded_len();
        let (head, mut source) = ok(signed.open(destination.identity(), UTC));
        let mut wire = alloc::vec::Vec::new();
        let mut scratch = [0; 7];
        while let StreamRead::Chunk(n) =
            ok(BlockingStreamSource::read_chunk(&mut source, &mut scratch))
        {
            wire.extend_from_slice(scratch.get(..n).unwrap_or_else(|| unreachable!()));
        }
        assert_eq!(ok(u64::try_from(wire.len())), encoded);
        let mut client = probe(&plan, head);
        client.expected = &wire;
        lease.complete();
        exercise(&plan, &client, || {
            TransferAuth::sigv4_stream(&snapshot, UTC, variant, 8192)
        });
    }
}

#[test]
fn rejected_signatures_and_replacement_sources_never_reach_the_adapter() {
    let mut host = [0; 253];
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let fields = headers();
    let mut plan = Plan::new(
        s3(&mut host),
        &mut audience,
        "/key",
        Method::Put,
        &fields,
        b"data",
    );
    plan.stream = ok(StreamPolicy::new(
        StreamKind::FiniteUpload,
        StreamFraming::Declared(4),
        StreamSinkMode::Direct,
        ok(StreamLimits::new(4, 4, 4, 16, 1)),
    ));
    let snapshot = plan.snapshot(keys());
    let client = Probe::new(&plan, BEARER);
    let mut scratch = [0xa5; 8];
    let mut replacement = ok(StreamFixtureSource::new(&[b"fake"]));
    let response = ResponseBuffer::new(&mut [], 0, &mut []);
    let error = plan
        .call(TransferAuth::sigv4(&snapshot, UTC))
        .upload_blocking(&client, NOW, &mut replacement, &mut scratch, response)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(
        error.into_error(),
        TransferFailure::Admission(DataError::Stream)
    );
    assert_eq!(replacement.observations(), 0);

    for (auth, cause) in [
        (
            TransferAuth::sigv4_stream(&snapshot, UTC, StreamingVariant::Signed, 8192),
            DataError::Stream,
        ),
        (
            TransferAuth::sigv4_stream(&snapshot, UTC, StreamingVariant::Signed, 1),
            DataError::Signing(SigningError::Limit),
        ),
        (
            TransferAuth::sigv4(&snapshot, UnixTime::from_seconds(u64::MAX)),
            DataError::Signing(SigningError::Timestamp),
        ),
    ] {
        let response = ResponseBuffer::new(&mut [], 0, &mut []);
        let error = ready(
            plan.call(auth)
                .upload_body_local(&client, NOW, &mut scratch, response),
        )
        .err()
        .unwrap_or_else(|| unreachable!());
        assert_eq!(error.phase(), DeliveryPhase::NotSent);
        assert_eq!(error.into_error(), TransferFailure::Admission(cause));
        ok(snapshot.reserve_dispatch(plan.scope, NOW)).complete();
    }
    assert_eq!(client.calls(), 0);
    assert_eq!(scratch, [0; 8]);

    plan.wire = plan.wire.with_body(&[]);
    let auth = TransferAuth::sigv4(&snapshot, UTC);
    assert_eq!(
        DataTransfer::new(plan.bound, plan.operation(true), plan.stream, auth).err(),
        Some(DataError::Stream)
    );
}
