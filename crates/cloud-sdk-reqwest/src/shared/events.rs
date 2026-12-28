use super::{RawHttpError, RawTransportFailure};
use cloud_sdk::transport::{
    AuthorizedEventExchange, BoundTransport, EndpointIdentity, EndpointIdentityError,
    TransportFailure,
};
use std::sync::Mutex;

/// One authorized POST. On HTTP 200 the checked response contains only
/// retained fields. Consume this exchange via `AuthorizedEventExchange`
/// to read the non-replayable source. No lock is held during I/O.
#[must_use]
pub struct EventExchange<'a, C, S> {
    pub(crate) client: &'a C,
    state: Mutex<State<S>>,
}

enum State<S> {
    New,
    Claimed,
    Ready(S),
}

impl<C, S> core::fmt::Debug for EventExchange<'_, C, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("EventExchange([redacted])")
    }
}

impl<'a, C, S> EventExchange<'a, C, S> {
    pub(crate) fn new(client: &'a C) -> Self {
        Self {
            client,
            state: Mutex::new(State::New),
        }
    }

    pub(crate) fn claim(&self) -> Result<(), RawTransportFailure> {
        let used = || TransportFailure::not_sent(RawHttpError::ResponseAlreadyCommitted);
        let mut state = self.state.lock().map_err(|_| used())?;
        if !matches!(*state, State::New) {
            return Err(used());
        }
        *state = State::Claimed;
        Ok(())
    }

    pub(crate) fn publish(&self, source: S) -> Result<(), RawTransportFailure> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| TransportFailure::response_started(RawHttpError::ResponseCommitFailed))?;
        *state = State::Ready(source);
        Ok(())
    }
}

impl<C: BoundTransport, S> BoundTransport for EventExchange<'_, C, S> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.client.endpoint_identity()
    }
}
impl<C: BoundTransport, S> AuthorizedEventExchange for EventExchange<'_, C, S> {
    type Source = S;
    fn into_source(self) -> Option<S> {
        match self.state.into_inner().ok()? {
            State::Ready(source) => Some(source),
            State::New | State::Claimed => None,
        }
    }
}
