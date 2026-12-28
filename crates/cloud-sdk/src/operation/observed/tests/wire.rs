use super::*;
use crate::authentication::{
    AsyncAuthenticatedTransport, AuthenticatedRequest, BlockingAuthenticatedTransport,
};
use crate::transport::{
    AsyncResponseStaging, BoundTransport, EndpointIdentityError, HeaderSensitivity,
    ResponseCompletion, ResponseMetadata, ResponseWriter,
};
use core::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy)]
pub(super) enum Behavior {
    Commit,
    Uncommitted,
    Pending,
    Fault,
    FaultAfterCommit,
}

pub(super) struct Wire {
    pub endpoint: EndpointIdentity<'static>,
    pub behavior: Behavior,
    pub fields: &'static [(&'static str, &'static [u8])],
    pub body: &'static [u8],
    pub status: StatusCode,
    calls: AtomicUsize,
}

impl Wire {
    pub fn new(code: u16) -> Self {
        Self {
            endpoint: endpoint(),
            behavior: Behavior::Commit,
            fields: FIELDS,
            body: FAILURE,
            status: status(code),
            calls: AtomicUsize::new(0),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Acquire)
    }

    fn fill_body(&self, destination: &mut [u8]) {
        let Some(target) = destination.get_mut(..self.body.len()) else {
            unreachable!("fixture exceeds caller storage")
        };
        target.copy_from_slice(self.body);
    }

    fn fill_headers(&self, destination: &mut ResponseHeaders<'_>) {
        for &(name, value) in self.fields {
            ok(destination.try_push(name, value, HeaderSensitivity::Sensitive));
        }
    }

    fn metadata(&self) -> ResponseMetadata {
        ResponseMetadata::EMPTY.with_rate_limit(ok(RateLimit::new(10, 0, 100)))
    }
}

impl BoundTransport for Wire {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(self.endpoint)
    }
}

impl BlockingAuthenticatedTransport for Wire {
    type Error = TransportFailure<()>;

    fn send_authenticated(
        &self,
        _request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        let mut attempt = ok(response.begin_attempt());
        self.fill_body(ok(attempt.body_mut()));
        self.fill_headers(ok(attempt.headers_mut()));
        match self.behavior {
            Behavior::Uncommitted => return Ok(()),
            Behavior::Fault => return Err(TransportFailure::possibly_sent(())),
            _ => {}
        }
        ok(attempt.commit(self.status, self.body.len(), self.metadata()));
        if matches!(self.behavior, Behavior::FaultAfterCommit) {
            return Err(TransportFailure::response_started(()));
        }
        Ok(())
    }
}

impl AsyncAuthenticatedTransport for Wire {
    type Error = TransportFailure<()>;

    async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        _request: AuthenticatedRequest<'r, 'p>,
        mut response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.calls.fetch_add(1, Ordering::AcqRel);
        self.fill_body(ok(response.body_mut()));
        self.fill_headers(ok(response.headers_mut()));
        match self.behavior {
            Behavior::Pending => core::future::pending().await,
            Behavior::Fault => Err(TransportFailure::possibly_sent(())),
            _ => Ok(ResponseCompletion::new(
                self.status,
                self.body.len(),
                self.metadata(),
            )),
        }
    }
}
