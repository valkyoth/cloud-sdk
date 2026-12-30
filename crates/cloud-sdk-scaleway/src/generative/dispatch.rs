use super::{
    Call, Error, Reply,
    prepare::{Authority, Context},
    reply,
};
use crate::{
    credentials::{BearerToken, CredentialDispatch, CredentialSnapshot},
    progress::{GateDecision, RateGate, RateHeaders},
};
use cloud_sdk::{
    authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    operation::{CheckedResponseGuard, PermitClock, PreparedExecutionError},
    rate_limit::WallClockTimestamp,
    retry::MonotonicInstant,
    transport::{
        AsyncAuthorizedRawHttpExecutor, BlockingAuthorizedRawHttpExecutor, BoundTransport,
        DeliveryClassified, DeliveryPhase, HeaderValue, LocalAuthorizedRawHttpExecutor,
        MAX_HEADER_VALUE_BYTES, ResponseHeaders, StatusCode, TransportFailure, TransportResponse,
    },
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};

mod bridge;
use bridge::Bridge;

/// Provider errors retain the delivery phase and any observed HTTP status.
pub type Failure = TransportFailure<Error>;

/// Caller time sources. Wall time is Unix seconds, monotonic ticks are
/// milliseconds from the same origin as the credential clock.
pub trait Clock: PermitClock {
    /// Fresh elapsed milliseconds. Never use wall time here.
    fn monotonic(&self) -> MonotonicInstant;
}

/// Cleared response workspace for one call, including an unpolled future.
pub struct Buffers<'a> {
    body: SecretBuffer<'a>,
    headers: SecretBuffer<'a>,
}

impl<'a> Buffers<'a> {
    /// Provide at least the reviewed response limit and enough retained header space.
    pub fn new(body: &'a mut [u8], headers: &'a mut [u8]) -> Self {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        Self {
            body: SecretBuffer::new(body),
            headers: SecretBuffer::new(headers),
        }
    }
}

fn failure(phase: DeliveryPhase, status: Option<StatusCode>, cause: Error) -> Failure {
    match phase {
        DeliveryPhase::NotSent => Failure::not_sent(cause),
        DeliveryPhase::PossiblySent => Failure::possibly_sent(cause),
        DeliveryPhase::ResponseStarted => status.map_or_else(
            || Failure::response_started(cause),
            |code| Failure::response_started_with_status(code, cause),
        ),
    }
}

fn rejected(error: &PreparedExecutionError<Failure>) -> Failure {
    match error {
        PreparedExecutionError::Transport(f) => failure(f.phase(), f.observed_status(), *f.error()),
        PreparedExecutionError::UnexpectedStatus(s) => {
            Failure::response_started_with_status(*s, Error::Response)
        }
        // Core checks the sole admitted status before applying media and body policy.
        PreparedExecutionError::ResponsePolicy(_) => {
            Failure::response_started_with_status(StatusCode::OK, Error::Response)
        }
        PreparedExecutionError::AuthorizationInvalid(e) => Failure::not_sent(Error::Permit(*e)),
        PreparedExecutionError::EndpointIdentity(_) | PreparedExecutionError::EndpointMismatch => {
            Failure::not_sent(Error::Binding)
        }
        _ => failure(error.delivery_phase(), None, Error::Response),
    }
}

fn reserve<'a>(
    context: Context<'_>,
    client: &impl BoundTransport,
    snapshot: &'a CredentialSnapshot<'_, BearerToken>,
    gate: &mut RateGate<'_>,
    now: MonotonicInstant,
    capacity: usize,
) -> Result<CredentialDispatch<'a, BearerToken>, Error> {
    let required = if context.request.operation().streaming() {
        context.limits.response.min(4096)
    } else {
        context.limits.response
    };
    if capacity < required {
        return Err(Error::Limit);
    }
    if !matches!(
        gate.check(context.rate, now).map_err(Error::Progress)?,
        GateDecision::Ready
    ) {
        return Err(Error::CoolingDown);
    }
    let destination = context.bound.destination();
    destination
        .verify_transport(client)
        .map_err(|_| Error::Binding)?;
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let binding = destination
        .authentication(&mut audience)
        .map_err(|_| Error::Binding)?;
    if binding.policy() != context.auth {
        return Err(Error::Binding);
    }
    let scope = binding.credential_scope().map_err(Error::Credential)?;
    snapshot
        .reserve_dispatch(scope, timestamp(now))
        .map_err(Error::Credential)
}

fn timestamp(now: MonotonicInstant) -> CredentialTimestamp {
    CredentialTimestamp::from_seconds(now.get().div_euclid(1000))
}

fn expose<'a>(
    guard: &mut Result<CredentialDispatch<'_, BearerToken>, Error>,
    now: MonotonicInstant,
    storage: &'a mut [u8],
) -> Result<HeaderValue<'a>, Error> {
    let guard = guard.as_mut().map_err(|e| *e)?;
    let len = guard
        .with_material(timestamp(now), |token| {
            token.with_token(|bytes| {
                let prefix = b"Bearer ";
                let length = prefix.len().checked_add(bytes.len()).ok_or(Error::Limit)?;
                let dest = storage.get_mut(..length).ok_or(Error::Limit)?;
                let (scheme, value) = dest.split_at_mut(prefix.len());
                scheme.copy_from_slice(prefix);
                value.copy_from_slice(bytes);
                Ok::<usize, Error>(length)
            })
        })
        .map_err(Error::Credential)??;
    let value =
        core::str::from_utf8(storage.get(..len).ok_or(Error::Limit)?).map_err(|_| Error::Input)?;
    HeaderValue::new(value).map_err(|_| Error::Input)
}

fn quota(
    context: Context<'_>,
    gate: &mut RateGate<'_>,
    clock: &impl Clock,
    headers: &ResponseHeaders<'_>,
) -> Result<(), Error> {
    let _ = gate
        .observe_headers(
            context.rate,
            RateHeaders::Generative,
            headers,
            WallClockTimestamp::new(clock.now().as_seconds()),
            clock.monotonic(),
        )
        .map_err(Error::Progress)?;
    Ok(())
}

fn classify(
    guard: Result<CredentialDispatch<'_, BearerToken>, Error>,
    result: &Result<CheckedResponseGuard<'_>, Failure>,
) -> Result<(), Failure> {
    let Ok(guard) = guard else {
        return Ok(());
    };
    if let Err(f) = result
        && f.phase() != DeliveryPhase::NotSent
    {
        match f.observed_status().map(StatusCode::get) {
            Some(401 | 403) => {
                return guard
                    .reject()
                    .map_err(|e| failure(f.phase(), f.observed_status(), Error::Credential(e)));
            }
            Some(200..) => {}
            _ => return Ok(()), // dropping an unclassified dispatch rejects its generation
        }
    }
    guard.complete();
    Ok(())
}

fn finish<R>(
    context: Context<'_>,
    clock: &impl Clock,
    gate: &mut RateGate<'_>,
    result: Result<CheckedResponseGuard<'_>, Failure>,
    observed: Result<(), Error>,
    decode: impl FnOnce(Context<'_>, &[u8]) -> Result<R, Error>,
) -> Result<R, Failure> {
    let checked = result.map_err(|f| match observed {
        Ok(()) => f,
        Err(cause) => f.map(|_| cause),
    })?;
    let status = checked.status();
    let started = |e| Failure::response_started_with_status(status, e);
    checked
        .with_headers(|h| {
            // Observation failures stop the matching gate, not this checked reply.
            let _ = quota(context, gate, clock, h);
            if matches!(context.request, super::Request::ListBatch(_))
                && crate::progress::PageObservation::HEADER_NAMES
                    .iter()
                    .any(|name| h.get(name).is_some())
            {
                return Err(Error::Response);
            }
            Ok(())
        })
        .map_err(started)?;
    checked
        .decode_owned(|response| decode(context, response.body()))
        .map_err(started)
}

// Route even known preflight errors through C13's transport boundary, so
// the permit records NotSent instead of looking like an abandoned attempt.
macro_rules! run {
    ($call:ident,$client:ident,$snapshot:ident,$clock:ident,$gate:ident,$buffers:ident,$local:literal,$execute:ident $(,$await:ident)?)=>{{
        let checked=if $call.context.request.operation().streaming(){Err(Error::Binding)}else{Ok(())};
        run!(@checked checked,reply::decode,$call,$client,$snapshot,$clock,$gate,$buffers,$local,$execute $(,$await)?)
    }};
    (@checked $preflight:ident,$decode:expr,$call:ident,$client:ident,$snapshot:ident,$clock:ident,$gate:ident,$buffers:ident,$local:literal,$execute:ident $(,$await:ident)?)=>{{
        let context=$call.context;
        let mut buffers=$buffers;
        let mut guard=$preflight.and_then(|_|reserve(context,$client,$snapshot,$gate,$clock.monotonic(),buffers.body.as_slice().len()));
        let mut observed=Ok(());
        let result={
            let mut field=[0;MAX_HEADER_VALUE_BYTES];
            let mut field=SecretBuffer::new(&mut field);
            let header=expose(&mut guard,$clock.monotonic(),field.as_mut_slice());
            let transport=Bridge::<_,$local>{client:$client,context,header};
            let observe=|r:TransportResponse<'_, '_>|{observed=quota(context,$gate,$clock,r.headers());};
            let body=buffers.body.as_mut_slice();
            let headers=buffers.headers.as_mut_slice();
            match $call.authority {
                Authority::Read(read)=>read.$execute(&transport,body,headers,observe)$(.$await)?.map_err(|e|rejected(&e)),
                Authority::Approved(attempt)=>attempt.$execute($clock,&transport,body,headers,observe)$(.$await)?.map_err(|e|rejected(e.execution())),
            }
        };
        classify(guard,&result)?;
        finish(context,$clock,$gate,result,observed,$decode)
    }};
}

mod events;
pub use events::{Events, StreamBuffers};

impl<'p, 'a> Call<'p, 'a> {
    /// Execute once on a trusted blocking authorized raw client.
    pub fn execute_blocking<T: BlockingAuthorizedRawHttpExecutor>(
        self,
        client: &T,
        snapshot: &CredentialSnapshot<'_, BearerToken>,
        clock: &impl Clock,
        gate: &mut RateGate<'_>,
        buffers: Buffers<'_>,
    ) -> Result<Reply, Failure>
    where
        T::Error: DeliveryClassified,
    {
        run!(
            self,
            client,
            snapshot,
            clock,
            gate,
            buffers,
            false,
            execute_blocking_observed
        )
    }

    /// Execute once in a Send future. Cancellation never authorizes replay.
    pub async fn execute_async<'w, T: AsyncAuthorizedRawHttpExecutor + Sync>(
        self,
        client: &'w T,
        snapshot: &'w CredentialSnapshot<'_, BearerToken>,
        clock: &'w (impl Clock + Sync),
        gate: &'w mut RateGate<'_>,
        buffers: Buffers<'w>,
    ) -> Result<Reply, Failure>
    where
        T::Error: DeliveryClassified,
        'p: 'w,
        'a: 'w,
    {
        run!(
            self,
            client,
            snapshot,
            clock,
            gate,
            buffers,
            false,
            execute_async_observed,
            await
        )
    }

    /// Execute with a local-only executor or clock.
    pub async fn execute_local<'w, T: LocalAuthorizedRawHttpExecutor>(
        self,
        client: &'w T,
        snapshot: &'w CredentialSnapshot<'_, BearerToken>,
        clock: &'w impl Clock,
        gate: &'w mut RateGate<'_>,
        buffers: Buffers<'w>,
    ) -> Result<Reply, Failure>
    where
        T::Error: DeliveryClassified,
        'p: 'w,
        'a: 'w,
    {
        run!(
            self,
            client,
            snapshot,
            clock,
            gate,
            buffers,
            true,
            execute_local_async_observed,
            await
        )
    }
}
