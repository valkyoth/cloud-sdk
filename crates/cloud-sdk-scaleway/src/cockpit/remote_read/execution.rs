use super::{
    Budget, Completion, Error, Observation, Prepared, Response, Scratch, Session, Submission,
    policy, session::Window,
};
use crate::{
    credentials::{CredentialDispatch, ProductToken},
    transfer::buffered::{Authorized, Fault, Local},
    workflow::Delivery,
};
use cloud_sdk::{
    authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    operation::{
        CheckedResponseGuard, PermitExecutionError, PreparedExecutionError, ResponsePolicyError,
    },
    transport::{
        AsyncAuthorizedRawHttpExecutor, BlockingAuthorizedRawHttpExecutor, DeliveryClassified,
        DeliveryPhase, HeaderValue, LocalAuthorizedRawHttpExecutor, MAX_HEADER_VALUE_BYTES,
        TransportFailure,
    },
};
use cloud_sdk_sanitization::SecretBuffer;
use core::{
    future::{Future, poll_fn},
    pin::pin,
    task::Poll,
};

type Failure = PermitExecutionError<TransportFailure<Fault>>;
type Outcome<'a> = Result<CheckedResponseGuard<'a>, Failure>;

fn failed(record: &mut Submission, error: Failure) -> Error {
    use PreparedExecutionError as E;
    record.phase = error.execution().delivery_phase();
    match error.execution() {
        E::Transport(failure) => {
            record.status = failure.observed_status().map(|s| s.get());
            match failure.error() {
                Fault::Binding => Error::Scope,
                Fault::Transport => Error::Transport,
            }
        }
        E::UnexpectedStatus(status) => {
            record.status = Some(status.get());
            if status.get() == 429 {
                Error::Throttled
            } else {
                Error::Status(status.get())
            }
        }
        E::ResponsePolicy(reason) => {
            // The core checked this operation's single status before media/body.
            record.status = Some(200);
            match reason {
                ResponsePolicyError::BodyTooLarge => Error::Limit,
                ResponsePolicyError::MissingContentType
                | ResponsePolicyError::InvalidContentType
                | ResponsePolicyError::UnexpectedContentType => Error::Media,
                _ => Error::Response,
            }
        }
        E::EndpointIdentity(_) | E::EndpointMismatch => Error::Scope,
        E::ResponseWriter(_) => Error::Response,
        E::AuthorizationRequired | E::AuthorizationInvalid(_) => Error::Intent,
    }
}

fn classify(
    dispatch: CredentialDispatch<'_, ProductToken>,
    record: Submission,
) -> Result<(), Error> {
    if matches!(record.status, Some(401 | 403)) {
        dispatch.reject().map_err(Error::Credential)?;
    } else if record.phase == DeliveryPhase::NotSent || matches!(record.status, Some(200..=599)) {
        dispatch.complete();
    }
    // Dropping an unclassified exchange conservatively rejects its generation.
    Ok(())
}

// Only this closed POST needs non-identity coding. Keep the general
// transfer policy unchanged; the C7 guard owns this one Bearer overlay.
fn authorize<'a>(
    dispatch: &mut CredentialDispatch<'_, ProductToken>,
    now: CredentialTimestamp,
    scratch: &'a mut SecretBuffer<'_>,
) -> Result<HeaderValue<'a>, Error> {
    let len = dispatch
        .with_material(now, |token| {
            token.with_token(|bytes| {
                let prefix = b"Bearer ";
                let len = prefix.len().checked_add(bytes.len()).ok_or(Error::Limit)?;
                let header = scratch.as_mut_slice().get_mut(..len).ok_or(Error::Limit)?;
                let (scheme, opaque) = header
                    .split_at_mut_checked(prefix.len())
                    .ok_or(Error::Limit)?;
                scheme.copy_from_slice(prefix);
                opaque.copy_from_slice(bytes);
                Ok::<_, Error>(len)
            })
        })
        .map_err(Error::Credential)??;
    let bytes = scratch.as_slice().get(..len).ok_or(Error::Limit)?;
    HeaderValue::new(core::str::from_utf8(bytes).map_err(|_| Error::Invalid)?)
        .map_err(|_| Error::Invalid)
}

async fn monitor<'a>(
    future: impl Future<Output = Outcome<'a>>,
    window: &mut Window,
    clock: &impl Fn() -> Observation,
) -> Result<Outcome<'a>, Error> {
    let mut future = pin!(future);
    let mut started = false;
    poll_fn(|cx| {
        if started && let Err(cause) = window.check(clock(), false) {
            return Poll::Ready(Err(cause));
        }
        started = true;
        future.as_mut().poll(cx).map(Ok)
    })
    .await
}

// The dispatch reservation, protected header storage and C13 permit must
// live in one frame until the result is classified or the future is dropped.
macro_rules! transaction {
    ($session:ident,$executor:ident,$prepared:ident,$nonce:ident,$budget:ident,$clock:ident,$scratch:ident,
        |$attempt:ident,$time:ident,$transport:ident,$window:ident| $send:expr) => {{
        let record = $session.last.as_mut().ok_or(Error::Intent)?;
        let first = $clock();
        let mut $window = Window::new(&$budget, first, $session.expires)?;
        let mut host = [0; 253];
        let dest = $session.source.destination(&mut host)?;
        dest.verify_transport($executor).map_err(|_| Error::Scope)?;
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let auth = dest
            .authentication(&mut audience)
            .map_err(|_| Error::Scope)?;
        let fields = policy::headers()?;
        let snapshot = $prepared.snapshot(dest, auth.policy(), &fields)?;
        let bound = dest
            .bind(snapshot.transport_request().target())
            .map_err(|_| Error::Scope)?;
        let context = $budget.context(
            $nonce,
            $session.credential.generation().get(),
            $prepared.bounds,
        )?;
        let mut digest = [0; 32];
        let mut plan = $budget.review(dest, snapshot, &context, &mut digest)?;
        let mut permit = plan.authorize(first.utc).map_err(|_| Error::Intent)?;
        let before = $clock();
        $window.check(before, true)?;
        let mut storage = [0; MAX_HEADER_VALUE_BYTES];
        let mut token = SecretBuffer::new(&mut storage);
        bound
            .destination()
            .verify_transport($executor)
            .map_err(|_| Error::Scope)?;
        let scope = auth.credential_scope().map_err(Error::Credential)?;
        let mut dispatch = $session
            .credential
            .reserve_dispatch(scope, before.monotonic)
            .map_err(Error::Credential)?;
        let authorization = match authorize(&mut dispatch, before.monotonic, &mut token) {
            Ok(header) => header,
            Err(error) => {
                dispatch.complete();
                return Err(error);
            }
        };
        let $transport = Authorized {
            executor: $executor,
            expected: dest.identity(),
            prepared: snapshot,
            wire: snapshot.transport_request(),
            authorization,
        };
        let observed = $clock();
        if let Err(cause) = $window.check(observed, true) {
            dispatch.complete();
            return Err(cause);
        }
        let $time = || observed.utc;
        let $attempt = match permit.begin(observed.utc) {
            Ok(attempt) => attempt,
            Err(_) => {
                dispatch.complete();
                return Err(Error::Intent);
            }
        };
        record.phase = DeliveryPhase::PossiblySent;
        record.delivery = Delivery::Failed(DeliveryPhase::PossiblySent);
        let result = match $send {
            Ok(Ok(reply)) => {
                record.phase = DeliveryPhase::ResponseStarted;
                record.status = Some(reply.status().get());
                $window
                    .check($clock(), false)
                    .and_then(|()| $prepared.checked(reply))
                    .and_then(|response| $window.check($clock(), false).map(|()| response))
            }
            Ok(Err(failure)) => Err(failed(record, failure)),
            Err(cause) => Err(cause),
        };
        record.delivery = permit.delivery();
        classify(dispatch, *record)?;
        result
    }};
}

impl Session<'_> {
    fn finish(&mut self, result: Result<Response, Error>) -> Result<Response, Error> {
        self.complete(match &result {
            Ok(_) => Completion::Checked,
            Err(Error::Cancelled) => Completion::Cancelled,
            Err(_) => Completion::Failed,
        });
        result
    }

    /// Issue one protected request through a trusted, origin-bound blocking
    /// executor. Its own timeout must independently bound the blocking call.
    pub fn submit_blocking<E: BlockingAuthorizedRawHttpExecutor + ?Sized>(
        &mut self,
        executor: &E,
        prepared: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        mut scratch: Scratch<'_>,
    ) -> Result<Response, Error>
    where
        E::Error: DeliveryClassified,
    {
        self.admit(&prepared, nonce, &budget, &mut scratch)?;
        let result = (|| {
            transaction!(
                self,
                executor,
                prepared,
                nonce,
                budget,
                clock,
                scratch,
                |attempt, time, transport, window| Ok::<_, Error>(attempt.execute_blocking(
                    &time,
                    &transport,
                    scratch.body,
                    scratch.headers
                ))
            )
        })();
        self.finish(result)
    }

    /// Reserve one Send operation. Dropping before the first poll spends the
    /// nonce without dispatch; dropping after handoff retains uncertainty.
    pub fn submit_async<E: AsyncAuthorizedRawHttpExecutor + Sync + ?Sized>(
        &mut self,
        executor: &E,
        prepared: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation + Send + Sync,
        mut scratch: Scratch<'_>,
    ) -> impl Future<Output = Result<Response, Error>> + Send
    where
        E::Error: DeliveryClassified,
    {
        let admitted = self.admit(&prepared, nonce, &budget, &mut scratch);
        async move {
            admitted?;
            let result = async {
                transaction!(
                    self,
                    executor,
                    prepared,
                    nonce,
                    budget,
                    clock,
                    scratch,
                    |attempt, time, transport, window| monitor(
                        attempt.execute_async(&time, &transport, scratch.body, scratch.headers),
                        &mut window,
                        &clock
                    )
                    .await
                )
            }
            .await;
            self.finish(result)
        }
    }

    /// Reserve one local operation. Dropping before the first poll spends the
    /// nonce without dispatch; dropping after handoff retains uncertainty.
    pub fn submit_local_async<E: LocalAuthorizedRawHttpExecutor + ?Sized>(
        &mut self,
        executor: &E,
        prepared: Prepared<'_>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        mut scratch: Scratch<'_>,
    ) -> impl Future<Output = Result<Response, Error>>
    where
        E::Error: DeliveryClassified,
    {
        let admitted = self.admit(&prepared, nonce, &budget, &mut scratch);
        async move {
            admitted?;
            let result = async {
                transaction!(
                    self,
                    executor,
                    prepared,
                    nonce,
                    budget,
                    clock,
                    scratch,
                    |attempt, time, transport, window| monitor(
                        attempt.execute_local_async(
                            &time,
                            &Local(transport),
                            scratch.body,
                            scratch.headers
                        ),
                        &mut window,
                        &clock
                    )
                    .await
                )
            }
            .await;
            self.finish(result)
        }
    }
}
