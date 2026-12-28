use super::*;
use core::sync::atomic::{AtomicUsize, Ordering};

pub(super) struct Wire<'a> {
    pub path: &'a str,
    pub method: Method,
    pub status: StatusCode,
    pub body: &'a [u8],
    pub headers: &'a [(&'a str, &'a [u8])],
    pub origin: EndpointIdentity<'static>,
    pub pending: bool,
    pub calls: AtomicUsize,
    pub(super) stream: Option<events::Source<'a>>,
}

impl<'a> Wire<'a> {
    pub(super) fn new(method: Method, path: &'a str, body: &'a [u8]) -> Self {
        Self {
            path,
            method,
            body,
            status: StatusCode::OK,
            headers: &[],
            origin: destination().identity(),
            pending: false,
            calls: AtomicUsize::new(0),
            stream: None,
        }
    }
    fn check(
        &self,
        expected: EndpointIdentity<'_>,
        value: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
    ) {
        assert_eq!(expected, self.origin);
        assert!(value.as_str() == "Bearer local-fixture");
        assert_eq!(request.target().as_str(), self.path);
        assert_eq!(request.method(), self.method);
        assert!(request.headers().get("authorization").is_none());
        for key in RateHeaders::Generative.names() {
            assert!(policy.admits_header(key));
        }
        assert!(policy.admits_header("content-type"));
        if self.stream.is_some() {
            assert_eq!(
                request.headers().get("accept").map(|h| h.value().as_str()),
                Some("text/event-stream")
            );
            assert_eq!(
                policy.media_policy(StatusCode::OK),
                ResponseMediaPolicy::Required(&[MediaType::EVENT_STREAM])
            );
            let body = ok(core::str::from_utf8(request.body()));
            assert!(
                body.contains("\"stream\":true") || body.contains("name=\"stream\"\r\n\r\ntrue")
            );
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
    fn output(&self, output: &mut [u8]) {
        output
            .get_mut(..self.body.len())
            .unwrap_or_else(|| unreachable!())
            .copy_from_slice(self.body);
    }
    fn retain(&self, headers: &mut ResponseHeaders<'_>) {
        ok(headers.try_push(
            "content-type",
            if self.stream.is_some() && self.status == StatusCode::OK {
                b"text/event-stream; charset=utf-8"
            } else {
                b"application/json"
            },
            HeaderSensitivity::Public,
        ));
        for (k, v) in self.headers {
            ok(headers.try_push(k, v, HeaderSensitivity::Public));
        }
    }
    pub(super) fn count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl BoundTransport for Wire<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.origin)
    }
}
impl BlockingRawHttpExecutor for Wire<'_> {
    type Error = TransportFailure<()>;
    fn execute(
        &self,
        _: TransportRequest<'_>,
        _: RawResponsePolicy<'_>,
        _: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        unreachable!("anonymous request")
    }
}
impl BlockingAuthorizedRawHttpExecutor for Wire<'_> {
    fn execute_authorized(
        &self,
        expected: EndpointIdentity<'_>,
        value: HeaderValue<'_>,
        request: TransportRequest<'_>,
        policy: RawResponsePolicy<'_>,
        output: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.check(expected, value, request, policy);
        let mut attempt = ok(output.begin_attempt());
        self.output(ok(attempt.body_mut()));
        self.retain(ok(attempt.headers_mut()));
        ok(attempt.commit(self.status, self.body.len(), ResponseMetadata::EMPTY));
        Ok(())
    }
}
impl AsyncRawHttpExecutor for Wire<'_> {
    type Error = TransportFailure<()>;
    async fn execute<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        _: TransportRequest<'r>,
        _: RawResponsePolicy<'p>,
        _: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        unreachable!("anonymous request")
    }
}
impl AsyncAuthorizedRawHttpExecutor for Wire<'_> {
    async fn execute_authorized<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        expected: EndpointIdentity<'r>,
        value: HeaderValue<'r>,
        request: TransportRequest<'r>,
        policy: RawResponsePolicy<'p>,
        mut output: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.check(expected, value, request, policy);
        self.output(ok(output.body_mut()));
        self.retain(ok(output.headers_mut()));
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
