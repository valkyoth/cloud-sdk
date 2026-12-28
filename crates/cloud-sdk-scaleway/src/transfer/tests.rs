use super::*;
use crate::{
    credentials::{
        BearerToken, CredentialError, CredentialMaterial, CredentialScope, CredentialSnapshot,
        Credentials, ProductToken,
    },
    endpoint::{Destination, GenerativePath},
    identity::{ProjectId, Region, ResourceName},
};
use cloud_sdk::{
    authentication::{AuthenticationScopePolicy, CredentialAttemptStatus, CredentialTimestamp},
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        RequestBodySensitivity, RequestSemantics, ResponsePolicy, RetryEligibility,
    },
    transport::*,
};
use cloud_sdk_testkit::{StreamFixtureSink, StreamFixtureSource};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

mod cancellation;
mod lifecycle;
mod local;
mod policy;
mod probe;
mod scope;
#[cfg(feature = "sigv4")]
mod signed;
mod tokens;
use probe::{Probe, Reply};

const NOW: CredentialTimestamp = CredentialTimestamp::from_seconds(10);
const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";
const PATH: &str = "/v2/test/image/blobs/fixture";
const BASIC: &str = "Basic bm9sb2dpbjpmaXh0dXJl";
const BEARER: &str = "Bearer fixture";

fn ok<T, E: fmt::Debug>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|e| unreachable!("unexpected fixture error: {e:?}"))
}

fn ready<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    for _ in 0..64 {
        if let Poll::Ready(value) = future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            return value;
        }
    }
    unreachable!("unexpected pending fixture")
}

fn send<F: Future + Send>(future: F) -> F {
    future
}

fn project() -> ProjectId<'static> {
    ok(ProjectId::new(PROJECT))
}

fn registry() -> Destination<'static> {
    ok(Destination::registry(
        project(),
        Region::FrPar,
        ok(ResourceName::new("test")),
    ))
}

fn bearer() -> BearerToken {
    let mut input = *b"fixture";
    let token = ok(BearerToken::from_mut_bytes(&mut input));
    assert_eq!(input, [0; 7]);
    token
}

fn product() -> ProductToken {
    let mut input = *b"fixture";
    let token = ok(ProductToken::from_mut_bytes(&mut input));
    assert_eq!(input, [0; 7]);
    token
}

fn exercise<'a>(plan: &Plan<'a>, client: &Probe<'_>, auth: impl Fn() -> TransferAuth<'a>) {
    for mode in 0..3 {
        let call = plan.call(auth());
        let mut scratch = [0xa5; 32];
        let mut bytes = [0xa5; 32];
        let mut header_bytes = [0xa5; 64];
        if plan.wire.method() == Method::Get {
            let mut sink = ok(StreamFixtureSink::new(&mut bytes, 1));
            let mut outcome = StreamOutcome::new();
            let result = match mode {
                0 => call.download_blocking(client, NOW, &mut sink, &mut scratch, &mut outcome),
                1 => ready(send(call.download_async(
                    client,
                    NOW,
                    &mut sink,
                    &mut scratch,
                    &mut outcome,
                ))),
                _ => ready(call.download_local(client, NOW, &mut sink, &mut scratch, &mut outcome)),
            };
            ok(result);
            assert!(sink.is_committed());
            assert_eq!(sink.bytes(), b"data");
            assert_eq!(sink.writes(), 4);
            assert_eq!(outcome.state(), StreamState::Complete);
        } else {
            let response = ResponseBuffer::new(&mut bytes, 32, &mut header_bytes);
            let mut source = ok(StreamFixtureSource::new(&[b"dat", b"a"]));
            let result = match (plan.wire.body().is_empty(), mode) {
                (true, 0) => call.upload_blocking(client, NOW, &mut source, &mut scratch, response),
                (true, 1) => ready(send(call.upload_async(
                    client,
                    NOW,
                    &mut source,
                    &mut scratch,
                    response,
                ))),
                (true, _) => {
                    ready(call.upload_local(client, NOW, &mut source, &mut scratch, response))
                }
                (false, 0) => call.upload_body_blocking(client, NOW, &mut scratch, response),
                (false, 1) => ready(send(call.upload_body_async(
                    client,
                    NOW,
                    &mut scratch,
                    response,
                ))),
                (false, _) => ready(call.upload_body_local(client, NOW, &mut scratch, response)),
            };
            assert_eq!(ok(result).status(), StatusCode::OK);
            assert_eq!(
                source.observations(),
                if plan.wire.body().is_empty() { 3 } else { 0 }
            );
            assert_eq!(bytes, [0; 32]);
            assert_eq!(header_bytes, [0; 64]);
        }
        assert_eq!(scratch, [0; 32]);
    }
    assert_eq!(client.calls(), 3);
}

fn headers() -> [RequestHeader<'static>; 1] {
    [ok(RequestHeader::new(
        "content-type",
        "application/octet-stream",
    ))]
}

struct Plan<'a> {
    bound: BoundTarget<'a>,
    service: ProviderService<'a>,
    authentication: AuthenticationScopePolicy<'a>,
    scope: CredentialScope<'a>,
    wire: TransportRequest<'a>,
    response: ResponsePolicy,
    stream: StreamPolicy,
}

impl<'a> Plan<'a> {
    fn new(
        destination: Destination<'a>,
        audience: &'a mut [u8],
        path: &'a str,
        method: Method,
        fields: &'a [RequestHeader<'a>],
        body: &'a [u8],
    ) -> Self {
        let binding = ok(destination.authentication(audience));
        let bound = ok(destination.bind(ok(RequestTarget::new(path))));
        let wire = TransportRequest::new(method, bound.target())
            .with_body(body)
            .with_headers(ok(RequestHeaders::new(fields)));
        let response = ok(ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Optional(&[MediaType::JSON]),
            ResponseBodyPolicy::Optional,
            1024,
        ));
        let (kind, mode) = if method == Method::Get {
            (StreamKind::FiniteDownload, StreamSinkMode::Transactional)
        } else {
            (StreamKind::FiniteUpload, StreamSinkMode::Direct)
        };
        let limits = ok(StreamLimits::new(1024, 32, 512, 2048, 2));
        let stream = ok(StreamPolicy::new(
            kind,
            StreamFraming::Declared(4),
            mode,
            limits,
        ));
        Self {
            bound,
            authentication: binding.policy(),
            scope: ok(binding.credential_scope()),
            service: ProviderService::new(
                SCALEWAY_PROVIDER_ID,
                destination.service(),
                destination.policy(),
            ),
            wire,
            response,
            stream,
        }
    }

    fn get(audience: &'a mut [u8]) -> Self {
        Self::new(registry(), audience, PATH, Method::Get, &[], &[])
    }

    fn operation(&self, identified: bool) -> PreparedRequest<'a> {
        let (impact, semantics) = if self.wire.method() == Method::Get {
            (OperationImpact::ReadOnly, RequestSemantics::Safe)
        } else {
            (OperationImpact::Mutation, RequestSemantics::NonIdempotent)
        };
        let metadata = ok(OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            CostIntent::NoKnownCost,
            RequestIdPolicy::Discard,
        ));
        let raw = ok(RawResponsePolicy::new(
            1024,
            32,
            ResponseMediaPolicy::Optional(&[MediaType::JSON]),
            ResponseMediaPolicy::Optional(&[MediaType::JSON]),
            &[],
            0,
        ));
        let prepared = ok(PreparedRequest::new(
            self.wire,
            self.service,
            metadata,
            self.response,
            self.authentication,
            raw,
            RequestBodySensitivity::Sensitive,
        ));
        if identified {
            prepared.with_operation_id(ok(OperationId::new("fixture_transfer")))
        } else {
            prepared
        }
    }

    fn call<'b>(&self, auth: TransferAuth<'b>) -> DataTransfer<'b>
    where
        'a: 'b,
    {
        ok(DataTransfer::new(
            self.bound,
            self.operation(true),
            self.stream,
            auth,
        ))
    }

    fn owner<M: CredentialMaterial>(&self, material: M) -> Credentials<'a, M> {
        ok(Credentials::new(self.scope, material, None, NOW))
    }

    fn snapshot<M: CredentialMaterial>(&self, material: M) -> CredentialSnapshot<'a, M> {
        ok(self.owner(material).snapshot(self.scope, NOW))
    }
}

#[cfg(feature = "blocking-rustls")]
#[test]
fn native_blocking_client_satisfies_provider_contract() {
    fn check<T: BlockingTransferExecutor>() {}
    check::<cloud_sdk_reqwest::blocking::RawBlockingClient>();
}

#[cfg(feature = "async-rustls")]
#[test]
fn native_async_client_satisfies_both_provider_contracts() {
    fn check<T: AsyncTransferExecutor + LocalTransferExecutor>() {}
    check::<cloud_sdk_reqwest::asynchronous::RawAsyncClient>();
}
