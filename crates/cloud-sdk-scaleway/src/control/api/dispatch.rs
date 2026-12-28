use super::intent::Subject;
use super::*;
use crate::control::execute::{
    Decision, PermitClock, PermitTimestamp, PlanError, PlanStorage, WallClockTimestamp,
};
use crate::control::{ControlClient, execute};
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified, DeliveryPhase};
use core::future::Future;
use core::marker::PhantomData;

mod read;

/// An immutable request snapshot, tied to the typed inputs, reviewed intent and trusted destination.
/// The target and encoded payload are cleared on drop. Source data is caller-owned.
#[must_use]
pub struct Prepared<'a, O: Operation> {
    wire: wire::Snapshot,
    subject: Subject<'a>,
    marker: PhantomData<O>,
}

impl<T: BoundTransport> ControlClient<'_, T> {
    /// Validate the complete request, including account, locality, wire encoding and
    /// operation-specific prerequisites. No authority or network access is implied.
    pub fn prepare<'a, O: Operation>(
        &'a self,
        request: &'a Record<'_, O>,
        intent: Intent<'a>,
    ) -> Result<Prepared<'a, O>> {
        let subject = Subject {
            destination: self.destination(),
            fields: &request.values,
            intent,
        };
        let spec = &O::SPEC;
        validation::request(O::definition(), subject.fields)?;
        subject.check(spec)?;
        let wire = wire::Snapshot::new(subject.destination, spec, O::definition(), subject.fields)?;
        Ok(Prepared {
            wire,
            subject,
            marker: PhantomData,
        })
    }
}

impl<O: Operation> Prepared<'_, O> {
    /// Inspect the exact, sensitive request in a scoped callback before confirming.
    /// Never log the arguments. Any copies made in the callback are caller-owned.
    pub fn inspect<R>(&self, check: impl FnOnce(Method, &str, Option<&[u8]>) -> R) -> Result<R> {
        Ok(check(
            O::SPEC.method,
            self.wire.target()?.as_str(),
            self.wire.body(),
        ))
    }

    /// Bind an independent decision to the exact operation, payload and scope.
    pub fn review<'a>(
        &'a self,
        decision: Decision<'a>,
        storage: &'a mut PlanStorage,
    ) -> core::result::Result<Reviewed<'a, O>, PlanError> {
        let spec = &O::SPEC;
        self.subject.check_apple_cost(spec, &decision)?;
        self.subject.check_dns_cost(spec, &decision)?;
        self.subject.check_qaas_cost(spec, &decision)?;
        let call = execute::Call {
            destination: self.subject.destination,
            target: self.wire.target().map_err(|_| PlanError::Policy)?,
            method: spec.method,
            operation: spec.operation,
            risk: spec.risk,
            precondition: spec.precondition,
            body: self.wire.body(),
            binary: spec.body == schema::Body::Binary,
            success: spec.reply,
        };
        Ok(Reviewed {
            plan: call.plan(decision, storage)?,
            subject: self.subject,
            marker: PhantomData,
        })
    }
}

/// A reviewed, typed wire plan. Retain the plan until the attempt is resolved.
#[must_use]
pub struct Reviewed<'a, O: Operation> {
    plan: execute::Plan<'a>,
    subject: Subject<'a>,
    marker: PhantomData<O>,
}

impl<O: Operation> Reviewed<'_, O> {
    /// Issue one dispatch handle, never an implicit retry.
    pub fn authorize(
        &mut self,
        now: PermitTimestamp,
    ) -> core::result::Result<Authorized<'_, O>, PlanError> {
        Ok(Authorized {
            dispatch: self.plan.authorize(now)?,
            subject: self.subject,
            marker: PhantomData,
        })
    }
}

/// A single-use typed attempt. Keep the handle after cancellation to reconcile it.
#[must_use]
pub struct Authorized<'a, O: Operation> {
    dispatch: execute::Dispatch<'a>,
    subject: Subject<'a>,
    marker: PhantomData<O>,
}

/// A local error never implies a network attempt. A decoding error after
/// checked HTTP delivery is not proof of a failed mutation.
#[non_exhaustive]
pub enum CallError<E> {
    /// Invalid fields, intent or destination before preparation.
    Contract(ContractError),
    /// Invalid or expired approval.
    Plan(PlanError),
    /// A transport, execution or observed provider error.
    Execute(execute::ExecuteError<E>),
    /// HTTP succeeded, but the operation-specific success decoder rejected the body.
    Decode(ContractError),
}

impl<E> fmt::Display for CallError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Contract(e) => e.fmt(out),
            Self::Decode(e) => write!(out, "Scaleway checked response rejected: {e}"),
            Self::Plan(e) => e.fmt(out),
            Self::Execute(e) => e.fmt(out),
        }
    }
}

impl<E> fmt::Debug for CallError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}
impl<E> core::error::Error for CallError<E> {}
impl<E: DeliveryClassified> DeliveryClassified for CallError<E> {
    fn delivery_phase(&self) -> DeliveryPhase {
        match self {
            Self::Contract(_) | Self::Plan(_) => DeliveryPhase::NotSent,
            Self::Execute(error) => error.delivery_phase(),
            Self::Decode(_) => DeliveryPhase::ResponseStarted,
        }
    }
}

macro_rules! asynchronous {
    ($method:ident,$transport:ident,$doc:literal $(,$send:ident,$sync:ident)?)=>{
        #[doc=$doc]
        pub fn $method<'t, T, C>(
            &'t mut self,client:&'t ControlClient<'_,T>,clock:&'t C,
            wall:WallClockTimestamp,body:&'t mut [u8],headers:&'t mut [u8],
        )->impl Future<Output=core::result::Result<ControlResponse<O>,CallError<T::Error>>> $(+$send)? + 't
        where T:BoundTransport + $transport $(+$sync)?, T::Error:DeliveryClassified, C:PermitClock + ?Sized $(+$sync)? {
            let subject=self.subject;
            let reserved=self.dispatch.$method(client,clock,wall,body,headers);
            async move {
                let response=reserved.await.map_err(CallError::Execute)?;
                response::decode(subject,response).map_err(CallError::Decode)
            }
        }
    };
}

impl<O: Operation> Authorized<'_, O> {
    /// Perform one checked execution and decode only this operation's success shape.
    pub fn execute_blocking<T, C>(
        &mut self,
        client: &ControlClient<'_, T>,
        clock: &C,
        wall: WallClockTimestamp,
        body: &mut [u8],
        headers: &mut [u8],
    ) -> core::result::Result<ControlResponse<O>, CallError<T::Error>>
    where
        T: BoundTransport + BlockingAuthenticatedTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
    {
        let response = self
            .dispatch
            .execute_blocking(client, clock, wall, body, headers)
            .map_err(CallError::Execute)?;
        response::decode(self.subject, response).map_err(CallError::Decode)
    }

    asynchronous!(
        execute_async,
        AsyncAuthenticatedTransport,
        "Reserve immediately, then send and decode once on a Send-capable executor.",
        Send,
        Sync
    );
    asynchronous!(
        execute_local_async,
        LocalAsyncAuthenticatedTransport,
        "Reserve immediately, then send and decode once on a local executor."
    );

    /// A checked HTTP response is not a guarantee of application or task success.
    #[must_use]
    pub const fn delivery(&self) -> execute::Delivery {
        self.dispatch.delivery()
    }

    /// Record the independently observed outcome of an uncertain attempt.
    pub fn reconcile(
        &mut self,
        outcome: execute::Resolution,
    ) -> core::result::Result<(), cloud_sdk::operation::ExecutionPermitError> {
        self.dispatch.reconcile(outcome)
    }
}
