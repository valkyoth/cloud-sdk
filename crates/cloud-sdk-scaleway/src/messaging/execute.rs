use super::{
    Budget, Completion, Error, FaultKind, Observation, Operation, Prepared, Response, Session,
    Submission, budget::Window, exchange,
};
use crate::{
    credentials::{AccessKeyPair, CredentialDispatch},
    transfer::{
        DataError, TransferAuth,
        buffered::{Authorized, Fault, Local},
    },
    workflow::Delivery,
};
use cloud_sdk::{
    authentication::MAX_SCOPE_VALUE_BYTES,
    operation::{PermitExecutionError, PreparedExecutionError, ResponsePolicyError},
    transport::{
        AsyncAuthorizedRawHttpExecutor, BlockingAuthorizedRawHttpExecutor, DeliveryClassified,
        DeliveryPhase, LocalAuthorizedRawHttpExecutor, RequestHeader, ResponseBuffer,
        TransportFailure,
    },
};
use core::{
    future::{Future, poll_fn},
    pin::pin,
    task::Poll,
};

/// Caller-owned scratch, cleared at construction of an execution and on drop,
/// including unpolled and cancelled futures. Request storage is separate.
pub struct Scratch<'a> {
    /// At least the approved response byte limit.
    pub body: &'a mut [u8],
    /// At least 140 bytes for the Content-Type name and its bounded value.
    pub headers: &'a mut [u8],
}

impl Scratch<'_> {
    fn open(self) -> Result<Self, Error> {
        drop(ResponseBuffer::new(self.body, 0, self.headers));
        if self.headers.len() < 140 {
            return Err(Error::Limit);
        }
        Ok(self)
    }
}

struct Failure {
    cause: Error,
    phase: DeliveryPhase,
    status: Option<u16>,
}

impl Failure {
    fn from_permit(error: PermitExecutionError<TransportFailure<Fault>>) -> Self {
        use PreparedExecutionError as E;
        let (cause, status) = match error.execution() {
            E::Transport(failure) => (
                match failure.error() {
                    Fault::Binding => Error::Scope,
                    Fault::Transport => Error::Transport,
                },
                failure.observed_status().map(|s| s.get()),
            ),
            E::UnexpectedStatus(status) => (Error::Status(status.get()), Some(status.get())),
            // The sole success status was checked before the core response policy.
            E::ResponsePolicy(reason) => (
                match reason {
                    ResponsePolicyError::MissingContentType
                    | ResponsePolicyError::InvalidContentType
                    | ResponsePolicyError::UnexpectedContentType => Error::MediaType,
                    ResponsePolicyError::BodyTooLarge => Error::Limit,
                    _ => Error::Response,
                },
                Some(200),
            ),
            E::EndpointIdentity(_) | E::EndpointMismatch => (Error::Scope, None),
            E::ResponseWriter(_) => (Error::Response, None),
            E::AuthorizationRequired | E::AuthorizationInvalid(_) => (Error::Intent, None),
        };
        Self {
            cause,
            phase: error.execution().delivery_phase(),
            status,
        }
    }
}

async fn monitor<T>(
    future: impl Future<Output = Result<T, PermitExecutionError<TransportFailure<Fault>>>>,
    window: &mut Window,
    clock: &impl Fn() -> Observation,
) -> Result<T, Failure> {
    let mut future = pin!(future);
    let mut started = false;
    poll_fn(|cx| {
        // The first poll follows the common last pre-dispatch observation
        // synchronously. An interrupted subsequent poll may have sent bytes.
        if started && let Err(cause) = window.check(clock()) {
            return Poll::Ready(Err(Failure {
                cause,
                phase: DeliveryPhase::PossiblySent,
                status: None,
            }));
        }
        started = true;
        future
            .as_mut()
            .poll(cx)
            .map(|result| result.map_err(Failure::from_permit))
    })
    .await
}

fn classify(
    dispatch: CredentialDispatch<'_, AccessKeyPair>,
    record: Submission,
    error: Option<&Error>,
) -> Result<(), Error> {
    let denied = matches!(error,Some(Error::Service(fault)) if fault.kind == FaultKind::Denied);
    if denied || matches!(record.status, Some(401 | 403)) {
        dispatch.reject().map_err(Error::Credential)?;
    } else if record.phase == DeliveryPhase::NotSent || record.status.is_some() {
        dispatch.complete();
    }
    // With no final status and uncertain delivery, C7 rejects on drop.
    Ok(())
}

// The same locals own the signed head, current generation, confirmation digest
// and writer until classification in all three modes. No detached authorization.
macro_rules! dispatch {
    ($session:ident,$query:ident,$executor:ident,$nonce:ident,$budget:ident,$clock:ident,$response:ident,
        |$attempt:ident,$time:ident,$transport:ident,$observe:ident,$window:ident| $send:expr) => {{
        let record = $session.last.as_mut().ok_or(Error::Intent)?;
        let $response = $response?;
        if $session
            .transport_timeout
            .is_some_and(|t| t != $budget.timeout_seconds)
        {
            return Err(Error::Deadline);
        }
        $budget.check(&$query, $response.body.len())?;
        let initial = $clock();
        let mut $window = $budget.start(initial, $session.expires)?;
        let destination = $session.scope.destination($query.action().service())?;
        destination
            .verify_transport($executor)
            .map_err(|_| Error::Scope)?;
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let binding = destination
            .authentication(&mut audience)
            .map_err(|_| Error::Scope)?;
        let content = RequestHeader::sensitive("content-type", $query.content_type())
            .map_err(|_| Error::Invalid)?;
        let headers = [content];
        let prepared = $query.snapshot(
            destination,
            binding.policy(),
            &headers,
            $budget.response_bytes,
        )?;
        let bound = destination
            .bind(prepared.transport_request().target())
            .map_err(|_| Error::Scope)?;
        let expected = destination.identity();
        let context = $budget.context($nonce, $session.credential.generation().get())?;
        let mut digest = [0; 32];
        let mut plan = $budget.confirm(
            $query.action(),
            prepared,
            destination,
            &context,
            &mut digest,
        )?;
        let mut permit = plan
            .authorize(initial.permit())
            .map_err(|_| Error::Intent)?;
        let signing = $clock();
        $window.before_send(signing)?;
        let mut dispatch = TransferAuth::sigv4(&$session.credential, signing.utc)
            .reserve_query(bound, prepared, $executor, signing.monotonic)
            .map_err(|e| match e {
                DataError::Credential(cause) => Error::Credential(cause),
                _ => Error::Scope,
            })?;
        let signed = match dispatch.sign(prepared, signing.monotonic, signing.utc) {
            Ok(value) => value,
            Err(_) => {
                dispatch.complete();
                return Err(Error::Signing);
            }
        };
        let mut entries = [content; 2];
        let opening = $clock();
        let admitted = $window
            .before_send(opening)
            .and_then(|()| $executor.endpoint_identity().map_err(|_| Error::Scope))
            .and_then(|actual| {
                if actual != expected {
                    return Err(Error::Scope);
                }
                exchange::handoff(&signed, actual, opening.utc, &mut entries)
            });
        let (wire, authorization) = match admitted {
            Ok(value) => value,
            Err(error) => {
                dispatch.complete();
                return Err(error);
            }
        };
        let $transport = Authorized {
            executor: $executor,
            expected,
            prepared,
            wire,
            authorization,
        };
        let mut observed = None;
        let $observe = |reply: cloud_sdk::transport::TransportResponse<'_, '_>| {
            observed = Some($query.service_error(reply))
        };
        let current = $clock();
        if let Err(cause) = $window.before_send(current) {
            dispatch.complete();
            return Err(cause);
        }
        if current.utc >= signed.expires_at() {
            dispatch.complete();
            return Err(Error::Signing);
        }
        let $time = || current.permit();
        let $attempt = match permit.begin(current.permit()) {
            Ok(attempt) => attempt,
            Err(_) => {
                dispatch.complete();
                return Err(Error::Intent);
            }
        };
        record.phase = DeliveryPhase::PossiblySent;
        record.delivery = Delivery::Failed(DeliveryPhase::PossiblySent);
        let result = match $send {
            Ok(reply) => {
                record.phase = DeliveryPhase::ResponseStarted;
                record.status = Some(reply.status().get());
                let decoded = $query.finish(reply);
                match $window.check($clock()) {
                    Err(error) if decoded.is_ok() => Err(error),
                    _ => decoded,
                }
            }
            Err(failure) => {
                record.phase = failure.phase;
                record.status = failure.status;
                Err(observed.unwrap_or(failure.cause))
            }
        };
        record.delivery = permit.delivery();
        classify(dispatch, *record, result.as_ref().err())?;
        result
    }};
}

impl Session<'_> {
    fn finish<T>(&mut self, result: Result<Response<T>, Error>) -> Result<Response<T>, Error> {
        self.complete(match &result {
            Ok(_) => Completion::Checked,
            Err(Error::Cancelled) => Completion::Cancelled,
            Err(_) => Completion::Failed,
        });
        result
    }

    /// Submit once, using a trusted executor with its own blocking timeout.
    /// The clock/cancellation probe runs before handoff and after completion.
    pub fn submit_blocking<T: Operation, E: BlockingAuthorizedRawHttpExecutor + ?Sized>(
        &mut self,
        executor: &E,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> Result<Response<T::Output>, Error>
    where
        E::Error: DeliveryClassified,
    {
        let response = scratch.open();
        self.admit(&query, nonce)?;
        let result = (|| {
            dispatch!(
                self,
                query,
                executor,
                nonce,
                budget,
                clock,
                response,
                |attempt, time, transport, observe, window| attempt
                    .execute_blocking_observed(
                        &time,
                        &transport,
                        response.body,
                        response.headers,
                        observe
                    )
                    .map_err(Failure::from_permit)
            )
        })();
        self.finish(result)
    }

    /// Submit one Send future. Dropping after handoff records uncertainty and
    /// releases the response staging guard and unclassified credential dispatch.
    pub fn submit_async<
        T: Operation + Send + Sync,
        E: AsyncAuthorizedRawHttpExecutor + Sync + ?Sized,
    >(
        &mut self,
        executor: &E,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation + Send + Sync,
        scratch: Scratch<'_>,
    ) -> impl Future<Output = Result<Response<T::Output>, Error>> + Send
    where
        E::Error: DeliveryClassified,
    {
        let response = scratch.open();
        let admitted = self.admit(&query, nonce);
        async move {
            admitted?;
            let result = async {
                dispatch!(
                    self,
                    query,
                    executor,
                    nonce,
                    budget,
                    clock,
                    response,
                    |attempt, time, transport, observe, window| monitor(
                        attempt.execute_async_observed(
                            &time,
                            &transport,
                            response.body,
                            response.headers,
                            observe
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

    /// Local asynchronous submission, also admitting non-Send clocks and executors.
    pub fn submit_local_async<T: Operation, E: LocalAuthorizedRawHttpExecutor + ?Sized>(
        &mut self,
        executor: &E,
        query: Prepared<'_, T>,
        nonce: u64,
        budget: Budget,
        clock: impl Fn() -> Observation,
        scratch: Scratch<'_>,
    ) -> impl Future<Output = Result<Response<T::Output>, Error>>
    where
        E::Error: DeliveryClassified,
    {
        let response = scratch.open();
        let admitted = self.admit(&query, nonce);
        async move {
            admitted?;
            let result = async {
                dispatch!(
                    self,
                    query,
                    executor,
                    nonce,
                    budget,
                    clock,
                    response,
                    |attempt, time, transport, observe, window| monitor(
                        attempt.execute_local_async_observed(
                            &time,
                            &Local(transport),
                            response.body,
                            response.headers,
                            observe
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
