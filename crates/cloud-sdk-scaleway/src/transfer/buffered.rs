//! Provider-private handoff for exact buffered requests. The permit executor
//! owns the response (including the checked error observer), not a stream sink.
use super::{DataError, DataTransfer, TransferAuth, dispatch::Admission};
#[cfg(any(feature = "queues", feature = "topics"))]
use crate::credentials::AccessKeyPair;
#[cfg(feature = "cockpit")]
use crate::credentials::ProductToken;
use crate::{credentials::CredentialDispatch, endpoint::BoundTarget};
use cloud_sdk::retry::{DigestAlgorithm, FingerprintHasher};
use cloud_sdk::{
    authentication::{
        AsyncAuthenticatedTransport, AuthenticatedRequest, BlockingAuthenticatedTransport,
        CredentialTimestamp, LocalAsyncAuthenticatedTransport,
    },
    operation::PreparedRequest,
    transport::{
        AsyncAuthorizedRawHttpExecutor, AsyncResponseStaging, BlockingAuthorizedRawHttpExecutor,
        BoundTransport, DeliveryClassified, DeliveryPhase, EndpointIdentity, EndpointIdentityError,
        HeaderValue, LocalAuthorizedRawHttpExecutor, ResponseCompletion, ResponseWriter,
        TransportFailure, TransportRequest,
    },
};
use cloud_sdk_sanitization::sanitize_bytes;
use sha2::{Digest, Sha256};

impl<'a> TransferAuth<'a> {
    /// Share the stream admission rules without converting a buffered operation
    /// into a stream or exposing dispatch authority to application code.
    #[cfg(any(feature = "queues", feature = "topics"))]
    pub(crate) fn reserve_query(
        self,
        bound: BoundTarget<'_>,
        request: PreparedRequest<'_>,
        transport: &(impl BoundTransport + ?Sized),
        now: CredentialTimestamp,
    ) -> Result<CredentialDispatch<'a, AccessKeyPair>, DataError> {
        DataTransfer::check_request(bound, request, &self)?;
        match self.reserve_at(bound, transport, now)? {
            Admission::Signed(dispatch, _, None) => Ok(dispatch),
            _ => Err(DataError::Family),
        }
    }
}

#[cfg(feature = "cockpit")]
impl<'a> TransferAuth<'a> {
    /// Issue only the scoped Bearer header, with no fallback or URL credential.
    pub(crate) fn cockpit_header<'b>(
        self,
        bound: BoundTarget<'b>,
        request: PreparedRequest<'b>,
        executor: &(impl BoundTransport + ?Sized),
        now: CredentialTimestamp,
        scratch: &'b mut cloud_sdk_sanitization::SecretBuffer<'_>,
    ) -> Result<(CredentialDispatch<'a, ProductToken>, HeaderValue<'b>), DataError> {
        use super::{CockpitAuth, wire::Proof};
        use cloud_sdk::transport::TransferAuthorization;
        if !matches!(self.0, super::auth::Family::Cockpit(_, CockpitAuth::Bearer)) {
            return Err(DataError::Family);
        }
        DataTransfer::check_request(bound, request, &self)?;
        let mut admission = self.reserve_at(bound, executor, now)?;
        let head = admission.prepare(request, now, scratch);
        let Admission::Product(dispatch, CockpitAuth::Bearer) = admission else {
            return Err(DataError::Family);
        };
        match head {
            Ok(Proof::Token(TransferAuthorization::Authorization(value))) => Ok((dispatch, value)),
            other => {
                dispatch.complete();
                Err(other.err().unwrap_or(DataError::Family))
            }
        }
    }
}

pub(crate) enum Fault {
    Binding,
    Transport,
}

type Failure = TransportFailure<Fault>;

fn classify(error: impl DeliveryClassified) -> Failure {
    if let Some(status) = error.observed_status() {
        return Failure::response_started_with_status(status, Fault::Transport);
    }
    match error.delivery_phase() {
        DeliveryPhase::NotSent => Failure::not_sent(Fault::Transport),
        DeliveryPhase::PossiblySent => Failure::possibly_sent(Fault::Transport),
        DeliveryPhase::ResponseStarted => Failure::response_started(Fault::Transport),
    }
}

/// Lives on the dispatch stack beside the credential guard. C13 supplies the
/// original reviewed request; only its own protected header overlay may be sent.
pub(crate) struct Authorized<'a, E: ?Sized> {
    pub(crate) executor: &'a E,
    pub(crate) expected: EndpointIdentity<'a>,
    pub(crate) prepared: PreparedRequest<'a>,
    pub(crate) wire: TransportRequest<'a>,
    pub(crate) authorization: HeaderValue<'a>,
}

impl<E: BoundTransport + ?Sized> BoundTransport for Authorized<'_, E> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.executor.endpoint_identity()
    }
}

impl<E: BoundTransport + ?Sized> Authorized<'_, E> {
    fn check(&self, received: AuthenticatedRequest<'_, '_>) -> Result<(), Failure> {
        let expected = self.prepared.transport_request();
        let actual = received.transport_request();
        // These are borrows of the exact reviewed slices, never re-encodings.
        if self.endpoint_identity() != Ok(self.expected)
            || received.policy() != self.prepared.authentication_policy()
            || received.response_policy() != self.prepared.raw_response_policy()
            || actual.method() != expected.method()
            || actual.target() != expected.target()
            || !core::ptr::eq(actual.body(), expected.body())
            || !core::ptr::eq(actual.headers().as_slice(), expected.headers().as_slice())
            || self.wire.method() != expected.method()
            || self.wire.target() != expected.target()
            || self.wire.body() != expected.body()
        {
            return Err(Failure::not_sent(Fault::Binding));
        }
        Ok(())
    }
}

impl<E> BlockingAuthenticatedTransport for Authorized<'_, E>
where
    E: BlockingAuthorizedRawHttpExecutor + ?Sized,
    E::Error: DeliveryClassified,
{
    type Error = Failure;

    fn send_authenticated(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Failure> {
        self.check(request)?;
        self.executor
            .execute_authorized(
                self.expected,
                self.authorization,
                self.wire,
                request.response_policy(),
                response,
            )
            .map_err(classify)
    }
}

impl<E> AsyncAuthenticatedTransport for Authorized<'_, E>
where
    E: AsyncAuthorizedRawHttpExecutor + Sync + ?Sized,
    E::Error: DeliveryClassified,
{
    type Error = Failure;

    async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: AuthenticatedRequest<'r, 'p>,
        response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Failure>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.check(request)?;
        self.executor
            .execute_authorized(
                self.expected,
                self.authorization,
                self.wire,
                request.response_policy(),
                response,
            )
            .await
            .map_err(classify)
    }
}

// The neutral traits implement local execution for every Send transport.
// A distinct wrapper admits executors that only implement the local trait.
pub(crate) struct Local<'a, E: ?Sized>(pub(crate) Authorized<'a, E>);

impl<E: BoundTransport + ?Sized> BoundTransport for Local<'_, E> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.0.endpoint_identity()
    }
}

impl<E> LocalAsyncAuthenticatedTransport for Local<'_, E>
where
    E: LocalAuthorizedRawHttpExecutor + ?Sized,
    E::Error: DeliveryClassified,
{
    type Error = Failure;

    async fn send_authenticated_local<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: AuthenticatedRequest<'r, 'p>,
        response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Failure>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.0.check(request)?;
        self.0
            .executor
            .execute_authorized_local(
                self.0.expected,
                self.0.authorization,
                self.0.wire,
                request.response_policy(),
                response,
            )
            .await
            .map_err(classify)
    }
}

/// Shared one-attempt fingerprint for sensitive bodies and query text.
pub(crate) struct PlanSha256;

impl FingerprintHasher for PlanSha256 {
    type Error = DataError;

    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }

    fn digest(&self, input: &[u8], output: &mut [u8]) -> Result<usize, DataError> {
        let target = output.get_mut(..32).ok_or(DataError::Encoding)?;
        let mut digest = Sha256::digest(input);
        target.copy_from_slice(&digest);
        sanitize_bytes(&mut digest);
        Ok(32)
    }
}
