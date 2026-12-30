//! Synthetic C7 product credentials and transport. No network or clock I/O.
use super::*;
use cloud_sdk::{
    authentication::{CredentialLifetime, CredentialTimestamp, UnixTime},
    operation::{CurrencyCode, PermitTimestamp, PermitValidity, PlanCost},
    transport::*,
};
use core::sync::atomic::{AtomicUsize, Ordering};

pub const NOW: u64 = 1_700_000_000;

pub fn ok<T, E: core::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("invalid fixture {e:?}"))
}

pub fn now() -> Observation {
    Observation {
        monotonic: CredentialTimestamp::from_seconds(10),
        utc: UnixTime::from_seconds(NOW),
        cancelled: false,
    }
}

pub fn budget() -> Budget {
    budget_for(Action::ReceiveMessage)
}

pub fn budget_for(action: Action) -> Budget {
    use cloud_sdk_scaleway::{
        messaging::Effect,
        workflow::{Approval, RemoteState},
    };
    let cost = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 6, 1, 2));
    let destructive = matches!(action.effect(), Effect::Acknowledge | Effect::Destroy);
    Budget {
        approval: if destructive {
            Approval::BillableDestructive(cost)
        } else {
            Approval::BillableMutation(cost)
        },
        remote: if destructive {
            RemoteState::Satisfied
        } else {
            RemoteState::Unchecked
        },
        validity: ok(PermitValidity::new(
            PermitTimestamp::from_seconds(NOW),
            PermitTimestamp::from_seconds(NOW.saturating_add(60)),
        )),
        max_delay_seconds: 5,
        timeout_seconds: 30,
        request_bytes: 8192,
        response_bytes: 4096,
    }
}

pub fn keys() -> AccessKeyPair {
    let mut access = *b"FIXTURE-ACCESS";
    let mut secret = *b"fixture-only";
    let keys = ok(AccessKeyPair::from_mut_bytes(&mut access, &mut secret));
    assert!(access.iter().chain(secret.iter()).all(|b| *b == 0));
    keys
}

pub fn owner<'a>(
    scope: &'a Scope,
    service: Service,
    scratch: &'a mut [u8],
    seconds: Option<u32>,
) -> Credentials<'a, AccessKeyPair> {
    let destination = ok(scope.destination(service));
    let binding = ok(destination.authentication(scratch));
    let lifetime = seconds.map(|n| ok(CredentialLifetime::from_expires_in(now().monotonic, n, 1)));
    ok(Credentials::new(
        ok(binding.credential_scope()),
        keys(),
        lifetime,
        now().monotonic,
    ))
}

pub const ALL: Permissions = Permissions {
    can_manage: true,
    can_publish: true,
    can_receive: true,
};

pub fn session<'a>(
    scope: Scope,
    service: Service,
    owner: &Credentials<'a, AccessKeyPair>,
) -> Session<'a> {
    ok(Session::new(scope, service, ALL, owner, now().monotonic, 0))
}

pub(super) fn next_nonce(session: &Session<'_>) -> Result<u64, Error> {
    session.high_water_mark().checked_add(1).ok_or(Error::Nonce)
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
    pub service: Service,
    pub status: StatusCode,
    pub media: &'a str,
    pub body: String,
    pub expected: Vec<u8>,
    pub header: Option<&'a str>,
    pub failure: Option<TransportFailure<()>>,
    pub pending: bool,
    pub switched: bool,
    pub signature: Option<&'a str>,
    calls: AtomicUsize,
    checks: AtomicUsize,
}

impl<'a> Mock<'a> {
    pub fn new(scope: &'a Scope, service: Service, body: String) -> Self {
        Self {
            origin: ok(scope.destination(service)).identity(),
            service,
            status: StatusCode::OK,
            media: "text/xml; charset=UTF-8",
            body,
            expected: Vec::new(),
            header: None,
            failure: None,
            pending: false,
            switched: false,
            signature: None,
            calls: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
        }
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
        assert_eq!(expected, self.origin);
        assert_eq!(request.method(), cloud_sdk::Method::Post);
        assert_eq!(request.target().path().as_str(), "/");
        assert!(matches!(request.target().query(), RequestQuery::Absent));
        assert_eq!(policy.body_limit(StatusCode::OK), 4096);
        assert_eq!(policy.body_limit(self.status), 4096);
        assert!(matches!(
            policy.media_policy(self.status),
            ResponseMediaPolicy::Required(_)
        ));
        assert!(policy.admits_header("content-type"));
        assert!(!policy.admits_header("set-cookie"));
        assert_eq!(
            request
                .headers()
                .get("content-type")
                .map(|v| v.value().as_str()),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(
            request
                .headers()
                .get("x-amz-date")
                .map(|v| v.value().as_str()),
            Some("20231114T221320Z")
        );
        for name in [
            "authorization",
            "host",
            "x-amz-content-sha256",
            "x-auth-token",
            "x-amz-security-token",
        ] {
            assert!(request.headers().get(name).is_none());
        }
        let service = match self.service {
            Service::Sqs => "sqs",
            Service::Sns => "sns",
        };
        let prefix = format!(
            "AWS4-HMAC-SHA256 Credential=FIXTURE-ACCESS/20231114/fr-par/{service}/aws4_request, SignedHeaders=content-type;host;x-amz-date, Signature="
        );
        let signature = auth
            .as_str()
            .strip_prefix(&prefix)
            .ok_or_else(|| TransportFailure::not_sent(()))?;
        assert_eq!(signature.len(), 64);
        assert!(signature.bytes().all(|b| b.is_ascii_hexdigit()));
        if let Some(expected) = self.signature {
            assert!(signature == expected);
        }
        assert!(request.body().starts_with(b"Action="));
        if !self.expected.is_empty() {
            assert_eq!(request.body(), self.expected);
        }
        if let Some(e) = self.failure {
            return Err(e);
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
