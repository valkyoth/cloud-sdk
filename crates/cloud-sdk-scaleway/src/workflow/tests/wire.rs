use super::*;
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, AuthenticatedRequest, BlockingAuthenticatedTransport,
    LocalAsyncAuthenticatedTransport,
};
use cloud_sdk::transport::{
    AsyncResponseStaging, BoundTransport, EndpointIdentityError, HeaderSensitivity,
    ResponseCompletion, ResponseMetadata, ResponseWriter, TransportFailure,
};
use core::cell::Cell;
use core::future::{Future, pending};
use core::sync::atomic::{AtomicUsize, Ordering};
use core::task::{Context, Poll, Waker};

pub(super) fn ready<F: Future>(future: F) -> F::Output {
    let mut future = core::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("fixture unexpectedly pending"),
    }
}

pub(super) fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

#[derive(Clone, Copy)]
pub(super) enum Reply {
    Success,
    Failure(DeliveryPhase),
    InvalidMedia,
    UnexpectedStatus,
    Pending,
}

pub(super) struct Wire {
    pub endpoint: EndpointIdentity<'static>,
    expected: &'static [u8],
    calls: AtomicUsize,
    reply: Reply,
}

type Fault = TransportFailure<()>;

impl Wire {
    pub fn new(expected: &'static [u8], reply: Reply) -> Self {
        Self {
            endpoint: endpoint(),
            expected,
            calls: AtomicUsize::new(0),
            reply,
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Acquire)
    }

    fn admit(&self, request: AuthenticatedRequest<'_, '_>) -> Result<StatusCode, Fault> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        assert_eq!(request.transport_request().body(), self.expected);
        assert_eq!(
            request.transport_request().target().path().as_str(),
            "/resources/fixture"
        );
        assert_eq!(
            request.policy().account_requirement(),
            ScopeRequirement::Required(value("organization"))
        );
        assert_eq!(
            request.policy().tenant_requirement(),
            ScopeRequirement::Required(value("project"))
        );
        match self.reply {
            Reply::Failure(phase) => Err(match phase {
                DeliveryPhase::NotSent => Fault::not_sent(()),
                DeliveryPhase::PossiblySent => Fault::possibly_sent(()),
                DeliveryPhase::ResponseStarted => Fault::response_started(()),
            }),
            Reply::UnexpectedStatus => Ok(StatusCode::TOO_MANY_REQUESTS),
            _ => Ok(StatusCode::OK),
        }
    }

    async fn stage(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        mut response: AsyncResponseStaging<'_, '_>,
    ) -> Result<ResponseCompletion, Fault> {
        let status = self.admit(request)?;
        write(ok(response.body_mut()));
        if !matches!(self.reply, Reply::InvalidMedia) {
            content_type(ok(response.headers_mut()));
        }
        if matches!(self.reply, Reply::Pending) {
            pending::<()>().await;
        }
        Ok(ResponseCompletion::new(status, 2, ResponseMetadata::EMPTY))
    }
}

fn write(bytes: &mut [u8]) {
    if let [a, b, ..] = bytes {
        *a = b'{';
        *b = b'}';
    } else {
        unreachable!("short response fixture");
    }
}

fn content_type(headers: &mut cloud_sdk::transport::ResponseHeaders<'_>) {
    ok(headers.try_push(
        "content-type",
        b"application/json",
        HeaderSensitivity::Public,
    ));
}

impl BoundTransport for Wire {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.endpoint)
    }
}

impl BlockingAuthenticatedTransport for Wire {
    type Error = Fault;

    fn send_authenticated(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Fault> {
        let status = self.admit(request)?;
        let mut attempt = ok(response.begin_attempt());
        write(ok(attempt.body_mut()));
        if !matches!(self.reply, Reply::InvalidMedia) {
            content_type(ok(attempt.headers_mut()));
        }
        ok(attempt.commit(status, 2, ResponseMetadata::EMPTY));
        Ok(())
    }
}

impl AsyncAuthenticatedTransport for Wire {
    type Error = Fault;

    async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: AuthenticatedRequest<'r, 'p>,
        response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Fault>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.stage(request, response).await
    }
}

pub(super) struct Local(pub Wire, pub Cell<usize>);

impl BoundTransport for Local {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.0.endpoint_identity()
    }
}

impl LocalAsyncAuthenticatedTransport for Local {
    type Error = Fault;

    async fn send_authenticated_local<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: AuthenticatedRequest<'r, 'p>,
        response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Fault>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.1.set(self.1.get().saturating_add(1));
        self.0.stage(request, response).await
    }
}
