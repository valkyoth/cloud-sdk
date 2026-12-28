use super::*;
use crate::cost::tests::approval;
use crate::identity::{ProjectId, Region};
use alloc::{format, string::ToString};
use cloud_sdk::{Method, transport::*};
use core::{
    future::Future,
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Waker},
};

mod authenticated;
mod client;
mod executor;
mod handoff;
mod login;
mod protocol;
mod stream;
mod upload;

#[test]
fn all_routes_execute() {
    crate::witness::verify(include_str!("tests/evidence.tsv"), || {
        client::check_head_fetch_and_publish_exact_bytes_in_all_modes();
        upload::signed_state_rotation_inclusive_range_and_whole_upload_digest();
    });
}

pub(super) const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";
const ID: &str = "01234567-89ab-4cde-8123-456789abcdef";
const NAME: &str = "team/app";
const HOST: &str = "rg.fr-par.scw.cloud";
const MANIFEST: &str = r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3},"layers":[]}"#;
const SHA: &str = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[track_caller]
pub(super) fn valid<T, E: core::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|e| unreachable!("fixture rejected: {e:?}"))
}

#[track_caller]
fn invalid<T, E>(result: Result<T, E>) -> E {
    result
        .err()
        .unwrap_or_else(|| unreachable!("invalid fixture accepted"))
}

fn repository() -> Repository<'static> {
    valid(Repository::new(
        valid(ProjectId::new(PROJECT)),
        Region::FrPar,
        NAME,
    ))
}

fn ready<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..128 {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
    unreachable!("fixture failed to complete")
}

fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

#[derive(Clone, Copy)]
enum Mode {
    Blocking,
    Send,
    Local,
}

const MODES: [Mode; 3] = [Mode::Blocking, Mode::Send, Mode::Local];

impl Mode {
    fn run<R: Send>(self, call: Call<'_, '_, Fixture<'_>, R>) -> Result<R, Failure> {
        let access = Access::anonymous();
        let operation = call.operation();
        let (mode, outcome) = match self {
            Self::Blocking => ("blocking", call.execute_blocking(access)),
            Self::Send => ("send", send(call.execute_async(access))),
            Self::Local => ("local", ready(call.execute_local_async(access))),
        };
        let checked = outcome?;
        crate::witness::record(operation.id(), operation.method(), mode);
        Ok(checked)
    }
}

struct Step<'a> {
    method: Method,
    target: &'a str,
    input: &'a [u8],
    fields: &'a [(&'a str, &'a str)],
    status: u16,
    headers: &'a [(&'a str, &'a str)],
    output: &'a [u8],
    fail: Option<TransportFailure<()>>,
}

impl<'a> Step<'a> {
    fn new(method: Method, target: &'a str, status: u16) -> Self {
        Self {
            method,
            target,
            status,
            input: &[],
            fields: &[],
            headers: &[],
            output: &[],
            fail: None,
        }
    }

    fn input(mut self, bytes: &'a [u8], fields: &'a [(&'a str, &'a str)]) -> Self {
        self.input = bytes;
        self.fields = fields;
        self
    }

    fn output(mut self, bytes: &'a [u8], fields: &'a [(&'a str, &'a str)]) -> Self {
        self.output = bytes;
        self.headers = fields;
        self
    }

    fn stage_body(&self, buffer: &mut [u8]) {
        valid(buffer.get_mut(..self.output.len()).ok_or(())).copy_from_slice(self.output);
    }

    fn stage_headers(&self, headers: &mut ResponseHeaders<'_>) {
        for (name, value) in self.headers {
            valid(headers.try_push(name, value.as_bytes(), HeaderSensitivity::Sensitive));
        }
    }

    fn status(&self) -> StatusCode {
        valid(StatusCode::new(self.status).ok_or(()))
    }
}

struct Fixture<'a> {
    steps: &'a [Step<'a>],
    sent: AtomicUsize,
    transfers: AtomicUsize,
    wait_before_download: bool,
    destination: crate::endpoint::Destination<'static>,
}

impl<'a> Fixture<'a> {
    fn new(steps: &'a [Step<'a>]) -> Self {
        Self {
            steps,
            sent: AtomicUsize::new(0),
            transfers: AtomicUsize::new(0),
            wait_before_download: false,
            destination: repository().destination(),
        }
    }

    fn client(&self) -> Client<'_, Self> {
        valid(Client::new(repository(), self))
    }

    fn complete(&self) {
        assert_eq!(self.sent.load(Ordering::Relaxed), self.steps.len());
    }

    fn next(
        &self,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
    ) -> Result<&Step<'a>, TransportFailure<()>> {
        let index = self.sent.fetch_add(1, Ordering::Relaxed);
        let step = valid(self.steps.get(index).ok_or(()));
        assert_eq!(request.method(), step.method);
        assert_eq!(request.target().as_str(), step.target);
        assert_eq!(request.body(), step.input);
        let headers = request.headers();
        assert_eq!(
            headers.as_slice().len(),
            step.fields.len().saturating_add(1)
        );
        assert_eq!(
            headers.get("accept-encoding").map(|h| h.value().as_str()),
            Some("identity")
        );
        for (name, value) in step.fields {
            assert_eq!(headers.get(name).map(|h| h.value().as_str()), Some(*value));
        }
        assert!(!policy.admits_header("authorization"));
        assert!(!policy.admits_header("set-cookie"));
        assert!(policy.admits_header("www-authenticate"));
        assert!(policy.admits_header("docker-content-digest"));
        if let Some(error) = step.fail {
            return Err(error);
        }
        Ok(step)
    }
}

impl BoundTransport for Fixture<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.destination.identity())
    }
}

impl BlockingRawHttpExecutor for Fixture<'_> {
    type Error = TransportFailure<()>;

    fn execute(
        &self,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        writer: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        let step = self.next(request, policy)?;
        let mut attempt = valid(writer.begin_attempt());
        step.stage_body(valid(attempt.body_mut()));
        step.stage_headers(valid(attempt.headers_mut()));
        valid(attempt.commit(step.status(), step.output.len(), ResponseMetadata::EMPTY));
        Ok(())
    }
}

impl BlockingAuthorizedRawHttpExecutor for Fixture<'_> {
    fn execute_authorized(
        &self,
        expected: EndpointIdentity<'_>,
        field: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.check_field(expected, field);
        BlockingRawHttpExecutor::execute(self, request, policy, response)
    }
}

impl AsyncRawHttpExecutor for Fixture<'_> {
    type Error = TransportFailure<()>;

    async fn execute<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        mut staging: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        let step = self.next(request, policy)?;
        step.stage_body(valid(staging.body_mut()));
        step.stage_headers(valid(staging.headers_mut()));
        Ok(ResponseCompletion::new(
            step.status(),
            step.output.len(),
            ResponseMetadata::EMPTY,
        ))
    }
}

impl AsyncAuthorizedRawHttpExecutor for Fixture<'_> {
    async fn execute_authorized<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        expected: EndpointIdentity<'r>,
        field: HeaderValue<'r>,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.check_field(expected, field);
        AsyncRawHttpExecutor::execute(self, request, policy, response).await
    }
}
