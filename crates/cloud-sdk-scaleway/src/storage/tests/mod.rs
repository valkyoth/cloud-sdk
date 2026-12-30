use super::*;
use crate::workflow::RemoteState;
use crate::{
    endpoint::S3Address,
    identity::{BucketName, ProjectId, Region},
};
use alloc::vec;
use cloud_sdk::{
    authentication::UnixTime,
    operation::{CurrencyCode, PermitTimestamp, PermitValidity, PlanCost},
    transport::*,
};
use core::{
    future::Future,
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Waker},
};

mod access;
mod authority;
mod boundary;
mod buckets;
mod coverage;
mod multipart;
mod objects;
mod pages;
mod policy;
mod producer;
mod transfers;

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";
const BUCKET: &str = "fixture-bucket";
const NOW: UnixTime = UnixTime::from_seconds(1_700_000_000);
const XML: &[(&str, &str)] = &[("content-type", "application/xml; charset=UTF-8")];

fn ok<T, E: core::fmt::Debug>(r: core::result::Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("unexpected fixture result: {e:?}"))
}

fn ready<F: Future>(f: F) -> F::Output {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!(),
    }
}

fn budget() -> Budget {
    Budget {
        cost: ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 6, 1, 2)),
        validity: ok(PermitValidity::new(
            PermitTimestamp::from_seconds(NOW.as_seconds()),
            PermitTimestamp::from_seconds(NOW.as_seconds().saturating_add(60)),
        )),
    }
}

fn storage(scratch: &mut EndpointStorage) -> Storage<'_> {
    ok(Storage::new(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        S3Address::VirtualHosted(ok(BucketName::new(BUCKET))),
        scratch,
    ))
}

use producer::snapshot as credentials;

struct Mock<'a> {
    endpoint: EndpointIdentity<'a>,
    status: StatusCode,
    headers: &'a [(&'a str, &'a str)],
    body: &'a [u8],
    calls: AtomicUsize,
    failure: Option<TransportFailure<()>>,
    pending: bool,
    pending_on: Option<usize>,
    early: bool,
    ranges: bool,
}

impl<'a> Mock<'a> {
    fn new(
        client: Storage<'a>,
        status: u16,
        headers: &'a [(&'a str, &'a str)],
        body: &'a [u8],
    ) -> Self {
        Self {
            endpoint: client.endpoint(),
            status: StatusCode::new(status).unwrap_or_else(|| unreachable!()),
            headers,
            body,
            calls: AtomicUsize::new(0),
            failure: None,
            pending: false,
            pending_on: None,
            early: false,
            ranges: false,
        }
    }

    fn check(
        &self,
        expected: EndpointIdentity<'_>,
        auth: HeaderValue<'_>,
        request: TransportRequest<'_>,
    ) {
        assert_eq!(expected, self.endpoint);
        if self.ranges {
            let range = if self.calls.load(Ordering::SeqCst) == 0 {
                "bytes=0-2"
            } else {
                "bytes=3-5"
            };
            assert_eq!(
                request.headers().get("range").map(|h| h.value().as_str()),
                Some(range)
            );
        }
        assert!(
            auth.as_str()
                .starts_with("AWS4-HMAC-SHA256 Credential=TESTACCESS/")
        );
        assert!(auth.as_str().contains("/s3/aws4_request"));
        for name in ["authorization", "host"] {
            assert!(request.headers().get(name).is_none());
        }
        for name in ["x-amz-date", "x-amz-content-sha256"] {
            assert!(request.headers().get(name).is_some());
        }
    }

    fn fill(&self, headers: &mut ResponseHeaders<'_>) {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.ranges {
            let range = if index == 0 {
                b"bytes 0-2/6"
            } else {
                b"bytes 3-5/6"
            };
            ok(headers.try_push("content-range", range, HeaderSensitivity::Sensitive));
        }
        for (name, value) in self.headers {
            ok(headers.try_push(name, value.as_bytes(), HeaderSensitivity::Sensitive));
        }
    }
}

impl BoundTransport for Mock<'_> {
    fn endpoint_identity(
        &self,
    ) -> core::result::Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.endpoint)
    }
}

impl BlockingRawHttpExecutor for Mock<'_> {
    type Error = TransportFailure<()>;

    fn execute(
        &self,
        _: TransportRequest<'_>,
        _: RawResponsePolicy<'_>,
        writer: &mut ResponseWriter<'_>,
    ) -> core::result::Result<(), Self::Error> {
        let mut a = ok(writer.begin_attempt());
        self.fill(ok(a.headers_mut()));
        if let Some(error) = self.failure {
            return Err(error);
        }
        ok(a.body_mut())
            .get_mut(..self.body.len())
            .ok_or(TransportFailure::response_started(()))?
            .copy_from_slice(self.body);
        a.commit(self.status, self.body.len(), ResponseMetadata::EMPTY)
            .map_err(|_| TransportFailure::response_started(()))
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
    ) -> core::result::Result<(), Self::Error> {
        self.check(expected, auth, request);
        BlockingRawHttpExecutor::execute(self, request, policy, writer)
    }
}

impl AsyncRawHttpExecutor for Mock<'_> {
    type Error = TransportFailure<()>;
    async fn execute<'e, 'r, 'p, 'w, 'b>(
        &'e self,
        _: TransportRequest<'r>,
        _: RawResponsePolicy<'p>,
        mut staging: AsyncResponseStaging<'w, 'b>,
    ) -> core::result::Result<ResponseCompletion, Self::Error>
    where
        'e: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.fill(ok(staging.headers_mut()));
        if let Some(error) = self.failure {
            return Err(error);
        }
        ok(staging.body_mut())
            .get_mut(..self.body.len())
            .ok_or(TransportFailure::response_started(()))?
            .copy_from_slice(self.body);
        if self.pending || self.pending_on == Some(self.calls.load(Ordering::SeqCst)) {
            core::future::pending::<()>().await;
        }
        Ok(ResponseCompletion::new(
            self.status,
            self.body.len(),
            ResponseMetadata::EMPTY,
        ))
    }
}

impl AsyncAuthorizedRawHttpExecutor for Mock<'_> {
    async fn execute_authorized<'e, 'r, 'p, 'w, 'b>(
        &'e self,
        expected: EndpointIdentity<'r>,
        auth: HeaderValue<'r>,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        staging: AsyncResponseStaging<'w, 'b>,
    ) -> core::result::Result<ResponseCompletion, Self::Error>
    where
        'e: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.check(expected, auth, request);
        AsyncRawHttpExecutor::execute(self, request, policy, staging).await
    }
}

// Re-prepare independently: a previously approved request may not be replayed.
fn exchange<'a, T: Send + Sync>(
    prepare: impl Fn() -> Result<Request<'a, T>>,
    action: Action,
    intent: Intent,
    status: u16,
    headers: &[(&str, &str)],
    wire: &[u8],
) -> Result<Reply<T>> {
    let first = prepare()?;
    assert_eq!(first.action(), action);
    let mut body = vec![0; first.response_capacity()];
    let mut storage = [0; MAX_RESPONSE_HEADER_BYTES];
    let mock = Mock::new(first.storage(), status, headers, wire);
    let mut result = None;
    for mode in 0..3 {
        let q = prepare()?;
        assert_eq!(q.target(), first.target());
        assert_eq!(q.body(), first.body());
        let approved = q.approve_observed(action, intent, budget(), RemoteState::Satisfied)?;
        let scratch = Scratch {
            body: &mut body,
            headers: &mut storage,
        };
        let creds = credentials(first.storage());
        let access = if action == Action::OptionsObject {
            Access::Anonymous(&producer::CLOCK)
        } else {
            Access::Signed(producer::access(&creds))
        };
        let current = match mode {
            0 => approved.execute_blocking(&mock, access, scratch),
            1 => ready(approved.execute_async(&mock, access, scratch)),
            _ => ready(approved.execute_local_async(&mock, access, scratch)),
        };
        assert!(body.iter().chain(storage.iter()).all(|b| *b == 0));
        if current.is_ok() {
            coverage::record(action, mode);
        }
        if let Some(previous) = &result {
            let code = |r: &Result<Reply<T>>| r.as_ref().map(|r| r.status.get()).map_err(|e| *e);
            assert_eq!(code(&current), code(previous));
        }
        result = Some(current);
    }
    assert_eq!(mock.calls.load(Ordering::SeqCst), 3);
    result.unwrap_or_else(|| unreachable!())
}
