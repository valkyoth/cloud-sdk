use super::*;
use cloud_sdk::{
    authentication::CredentialLifetime,
    operation::{CurrencyCode, PermitValidity, PlanCost},
    transport::*,
};
use core::sync::atomic::{AtomicUsize, Ordering};

pub fn ok<T, E: core::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("invalid fixture {e:?}"))
}

pub(super) fn next_nonce(session: &Session<'_>) -> u64 {
    ok(session
        .high_water_mark()
        .checked_add(1)
        .ok_or("consent counter exhausted"))
}

pub fn now() -> Observation {
    Observation {
        monotonic: CredentialTimestamp::from_seconds(10),
        utc: PermitTimestamp::from_seconds(1_700_000_000),
        cancelled: false,
    }
}

pub fn budget(action: Action) -> Budget {
    let cost = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 6, 1, 2));
    Budget {
        action,
        approval: match action.risk() {
            Risk::BillableRead => Approval::BillableRead(cost),
            Risk::BillableMutation => Approval::BillableMutation(cost),
            Risk::BillableDestructive => Approval::BillableDestructive(cost),
            _ => unreachable!(),
        },
        validity: ok(PermitValidity::new(
            now().utc,
            PermitTimestamp::from_seconds(1_700_000_120),
        )),
        remote: RemoteState::Satisfied,
        max_delay_seconds: 5,
        timeout_seconds: 30,
    }
}

pub fn owner<'a>(
    source: Source<'a>,
    host: &'a mut [u8],
    audience: &'a mut [u8],
) -> Credentials<'a, ProductToken> {
    let dest = ok(source.destination(host));
    let auth = ok(dest.authentication(audience));
    let scope = ok(auth.credential_scope());
    let mut raw = *b"synthetic-token";
    let token = ok(ProductToken::from_mut_bytes(&mut raw));
    assert!(raw.iter().all(|b| *b == 0));
    let validity = ok(CredentialLifetime::from_expires_in(now().monotonic, 90, 1));
    ok(Credentials::new(
        scope,
        token,
        Some(validity),
        now().monotonic,
    ))
}

pub fn ready<F: Future>(f: F) -> F::Output {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("unexpected pending synthetic transport"),
    }
}

pub fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

pub struct Buffers {
    pub body: [u8; 4096],
    pub headers: [u8; 256],
}
impl Buffers {
    pub fn new() -> Self {
        Self {
            body: [5; 4096],
            headers: [6; 256],
        }
    }
    pub fn scratch(&mut self) -> Scratch<'_> {
        Scratch {
            body: &mut self.body,
            headers: &mut self.headers,
        }
    }
    pub fn cleared(&self) {
        assert!(self.body.iter().chain(self.headers.iter()).all(|b| *b == 0));
    }
}

pub struct Mock<'a> {
    pub origin: EndpointIdentity<'a>,
    pub status: StatusCode,
    pub media: &'a str,
    pub body: String,
    pub header: Option<&'a str>,
    pub failure: Option<TransportFailure<()>>,
    pub pending: bool,
    pub switched: bool,
    calls: AtomicUsize,
    checks: AtomicUsize,
    action: Action,
    target: String,
    content: Option<&'static str>,
    payload: Vec<u8>,
}

impl<'a> Mock<'a> {
    pub fn new(host: &'a mut [u8], p: &Prepared<'_>, media: &'a str, body: &str) -> Self {
        let d = p.action().descriptor();
        let dest = ok(source(d.kind).destination(host));
        Self {
            origin: dest.identity(),
            status: StatusCode::new(d.status).unwrap_or(StatusCode::OK),
            media,
            body: body.into(),
            header: None,
            failure: None,
            pending: false,
            switched: false,
            calls: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
            action: p.action(),
            target: p.target().into(),
            content: p.content_type(),
            payload: p.body().into(),
        }
    }

    pub fn received_target(&self) -> String {
        assert_eq!(self.calls(), 3);
        self.target.clone()
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn check(
        &self,
        expected: EndpointIdentity<'_>,
        auth: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
    ) -> Result<(), TransportFailure<()>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(auth.as_str() == "Bearer synthetic-token");
        assert_eq!(expected, self.origin);
        assert_eq!(request.target().as_str(), self.target);
        assert_eq!(request.body(), self.payload);
        assert_eq!(request.method(), self.action.descriptor().method);
        assert_eq!(
            request
                .headers()
                .get("content-type")
                .map(|h| h.value().as_str()),
            self.content
        );
        assert!(request.headers().get("accept").is_some());
        assert_eq!(
            request.headers().as_slice().len(),
            if self.content.is_some() { 2 } else { 1 }
        );
        for name in [
            "authorization",
            "x-token",
            "x-auth-token",
            "x-scope-orgid",
            "host",
            "cookie",
        ] {
            assert!(request.headers().get(name).is_none());
        }
        assert_eq!(policy.body_limit(self.status), 4096);
        assert!(policy.admits_header("content-type"));
        assert!(!policy.admits_header("location"));
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        Ok(())
    }

    fn fill(&self, headers: &mut ResponseHeaders<'_>) {
        if !self.media.is_empty() {
            ok(headers.try_push(
                "content-type",
                self.media.as_bytes(),
                HeaderSensitivity::Sensitive,
            ));
        }
        if let Some(name) = self.header {
            ok(headers.try_push(name, b"extra", HeaderSensitivity::Sensitive));
        }
    }
}

impl BoundTransport for Mock<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        if self.switched && self.checks.fetch_add(1, Ordering::SeqCst) > 0 {
            return EndpointIdentity::new(EndpointScheme::Https, "other.example", 443, "/");
        }
        Ok(self.origin)
    }
}

impl BlockingRawHttpExecutor for Mock<'_> {
    type Error = TransportFailure<()>;
    fn execute(
        &self,
        _: TransportRequest<'_>,
        _: RawResponsePolicy<'_>,
        _: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        unreachable!("unsigned dispatch")
    }
}

impl BlockingAuthorizedRawHttpExecutor for Mock<'_> {
    fn execute_authorized(
        &self,
        expected: EndpointIdentity<'_>,
        auth: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        writer: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.check(expected, auth, request, policy)?;
        let mut a = ok(writer.begin_attempt());
        self.fill(ok(a.headers_mut()));
        ok(a.body_mut())
            .get_mut(..self.body.len())
            .ok_or_else(|| TransportFailure::response_started(()))?
            .copy_from_slice(self.body.as_bytes());
        a.commit(self.status, self.body.len(), ResponseMetadata::EMPTY)
            .map_err(|_| TransportFailure::response_started(()))
    }
}

impl AsyncRawHttpExecutor for Mock<'_> {
    type Error = TransportFailure<()>;
    async fn execute<'e, 'r, 'p, 'w, 'b>(
        &'e self,
        _: TransportRequest<'r>,
        _: RawResponsePolicy<'p>,
        _: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        'e: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        unreachable!("unsigned async dispatch")
    }
}

impl AsyncAuthorizedRawHttpExecutor for Mock<'_> {
    async fn execute_authorized<'e, 'r, 'p, 'w, 'b>(
        &'e self,
        expected: EndpointIdentity<'r>,
        auth: HeaderValue<'r>,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        mut staging: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        'e: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.check(expected, auth, request, policy)?;
        self.fill(ok(staging.headers_mut()));
        ok(staging.body_mut())
            .get_mut(..self.body.len())
            .ok_or_else(|| TransportFailure::response_started(()))?
            .copy_from_slice(self.body.as_bytes());
        if self.pending {
            core::future::pending::<()>().await;
        }
        Ok(ResponseCompletion::new(
            self.status,
            self.body.len(),
            ResponseMetadata::EMPTY,
        ))
    }
}
