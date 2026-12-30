use super::*;
use cloud_sdk::{
    authentication::CredentialLifetime,
    operation::{CurrencyCode, PermitValidity, PlanCost},
    transport::*,
};
use core::sync::atomic::{AtomicUsize, Ordering};

pub fn now() -> Observation {
    Observation {
        monotonic: CredentialTimestamp::from_seconds(10),
        utc: PermitTimestamp::from_seconds(1_700_000_000),
        cancelled: false,
    }
}

pub fn budget() -> Test<Budget> {
    let cost = PlanCost::new(CurrencyCode::new("EUR")?, 6, 1, 2)?;
    Ok(Budget {
        approval: Approval::BillableMutation(cost),
        validity: PermitValidity::new(now().utc, PermitTimestamp::from_seconds(1_700_000_120))?,
        max_delay_seconds: 5,
        timeout_seconds: 30,
    })
}

pub fn owner<'a>(
    source: Source<'a>,
    host: &'a mut [u8],
    audience: &'a mut [u8],
) -> Test<Credentials<'a, ProductToken>> {
    let dest = source.destination(host)?;
    let auth = dest.authentication(audience)?;
    let scope = auth.credential_scope()?;
    let mut raw = *b"synthetic-token";
    let token = ProductToken::from_mut_bytes(&mut raw)?;
    assert!(raw.iter().all(|b| *b == 0));
    let validity = CredentialLifetime::from_expires_in(now().monotonic, 90, 1)?;
    Ok(Credentials::new(
        scope,
        token,
        Some(validity),
        now().monotonic,
    )?)
}

pub fn session<'a>(owner: &Credentials<'a, ProductToken>) -> Test<Session<'a>> {
    Ok(Session::new(
        source()?,
        &[Grant::ReadMetrics],
        owner,
        now().monotonic,
        0,
    )?)
}

pub(super) fn next_nonce(session: &Session<'_>) -> Test<u64> {
    session
        .high_water_mark()
        .checked_add(1)
        .ok_or_else(|| "consent counter exhausted".into())
}

pub fn ready<F: Future>(f: F) -> Test<F::Output> {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => Ok(value),
        Poll::Pending => Err("unexpected pending synthetic transport".into()),
    }
}

pub fn send<F: Future + Send>(future: F) -> Test<F::Output> {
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
    pub body: &'a [u8],
    pub coding: &'a str,
    pub header: Option<&'a str>,
    pub failure: Option<TransportFailure<()>>,
    pub pending: bool,
    pub switched: bool,
    calls: AtomicUsize,
    checks: AtomicUsize,
}

impl<'a> Mock<'a> {
    pub fn new(host: &'a mut [u8]) -> Test<Self> {
        let dest = source()?.destination(host)?;
        Ok(Self {
            origin: dest.identity(),
            status: StatusCode::OK,
            media: "application/x-protobuf",
            coding: "snappy",
            body: REPLY,
            header: None,
            failure: None,
            pending: false,
            switched: false,
            calls: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
        })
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
        assert_eq!(
            expected.host(),
            "22222222-2222-4333-8444-555555555555.metrics.cockpit.fr-par.scw.cloud"
        );
        assert_eq!(request.target().as_str(), "/prometheus/api/v1/read");
        assert_eq!(request.body(), POST);
        assert_eq!(request.method(), cloud_sdk::Method::Post);
        assert_eq!(request.headers().as_slice().len(), 5);
        for (name, value) in [
            ("accept", "application/x-protobuf"),
            ("accept-encoding", "snappy"),
            ("content-type", "application/x-protobuf"),
            ("content-encoding", "snappy"),
            ("x-prometheus-remote-read-version", "0.1.0"),
        ] {
            assert_eq!(
                request.headers().get(name).map(|h| h.value().as_str()),
                Some(value)
            );
        }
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
        assert!(policy.admits_header("content-encoding"));
        assert!(!policy.admits_header("location"));
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        Ok(())
    }

    fn fill(&self, headers: &mut ResponseHeaders<'_>) -> Result<(), TransportFailure<()>> {
        for (name, value) in [
            ("content-type", self.media),
            ("content-encoding", self.coding),
        ] {
            if !value.is_empty() {
                headers
                    .try_push(name, value.as_bytes(), HeaderSensitivity::Sensitive)
                    .map_err(|_| TransportFailure::response_started(()))?;
            }
        }
        if let Some(name) = self.header {
            headers
                .try_push(name, b"extra", HeaderSensitivity::Sensitive)
                .map_err(|_| TransportFailure::response_started(()))?;
        }
        Ok(())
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
        Err(TransportFailure::not_sent(()))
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
        let mut a = writer
            .begin_attempt()
            .map_err(|_| TransportFailure::not_sent(()))?;
        self.fill(
            a.headers_mut()
                .map_err(|_| TransportFailure::response_started(()))?,
        )?;
        a.body_mut()
            .map_err(|_| TransportFailure::response_started(()))?
            .get_mut(..self.body.len())
            .ok_or_else(|| TransportFailure::response_started(()))?
            .copy_from_slice(self.body);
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
        Err(TransportFailure::not_sent(()))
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
        self.fill(
            staging
                .headers_mut()
                .map_err(|_| TransportFailure::response_started(()))?,
        )?;
        staging
            .body_mut()
            .map_err(|_| TransportFailure::response_started(()))?
            .get_mut(..self.body.len())
            .ok_or_else(|| TransportFailure::response_started(()))?
            .copy_from_slice(self.body);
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
