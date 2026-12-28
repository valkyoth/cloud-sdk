use super::{
    Authority, Delivery, ExecuteError, PermitClock, ProviderError, Resolution, Response,
    WallClockTimestamp,
};
use crate::control::ControlClient;
use crate::endpoint::Destination;
use crate::workflow::{Attempt, Permit, ReadRequest};
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
};
use cloud_sdk::operation::{CheckedResponseGuard, ExecutionPermitError};
use cloud_sdk::transport::{BoundTransport, DeliveryClassified, DeliveryPhase, TransportResponse};
use cloud_sdk_sanitization::sanitize_bytes;
use core::future::Future;

type Reservation<'p, 'a> = Authority<&'p mut Option<ReadRequest<'a>>, Attempt<'p, 'a>>;

// Do not capture a transport error in an unpolled future: the transport
// has not run yet and its error type need not be Send.
enum Rejected {
    Destination,
    Authorization(ExecutionPermitError),
}

impl<E> From<Rejected> for ExecuteError<E> {
    fn from(value: Rejected) -> Self {
        match value {
            Rejected::Destination => Self::Destination,
            Rejected::Authorization(error) => Self::Authorization(error),
        }
    }
}

/// Retain this handle across execution to inspect cancellation and reconcile
/// uncertain effects. It owns exactly one reservation, including for a read.
#[must_use]
pub struct Dispatch<'a> {
    destination: Destination<'a>,
    authority: Authority<Option<ReadRequest<'a>>, Permit<'a>>,
    delivery: Delivery,
}

// Only the transport method and Send/Sync bounds differ. Both paths reserve
// before returning and let the neutral attempt validate time at first poll.
macro_rules! asynchronous {
    ($name:ident, $observed:ident, $transport:ident, $doc:literal $(, $send:ident, $sync:ident)?) => {
        #[doc = $doc]
        pub fn $name<'t, 'b, T, C>(
            &'t mut self,
            client: &'t ControlClient<'_, T>,
            clock: &'t C,
            wall: WallClockTimestamp,
            body: &'b mut [u8],
            headers: &'b mut [u8],
        ) -> impl Future<Output = Result<Response<'b>, ExecuteError<T::Error>>> $(+ $send)? + 't
        where
            T: $transport + BoundTransport $(+ $sync)?,
            T::Error: DeliveryClassified,
            C: PermitClock + ?Sized $(+ $sync)?,
            'a: 't,
            'b: 't,
        {
            sanitize_bytes(body);
            sanitize_bytes(headers);
            let reserved = self.reserve(client.destination(), clock);
            async move {
                let (reservation, record) = reserved?;
                let mut provider = None;
                let observe = |view: TransportResponse<'_, '_>| provider = Some(ProviderError::decode(view, wall));
                let result = match reservation {
                    Reservation::Read(read) => take_read(read)?.$observed(&client.transport, body, headers, observe)
                        .await.map_err(|execution| ExecuteError::Read { execution, provider }),
                    Reservation::Confirmed(attempt) => attempt.$observed(clock, &client.transport, body, headers, observe)
                        .await.map_err(|execution| ExecuteError::Permit { execution, provider }),
                };
                finish(record, result, wall)
            }
        }
    };
}

impl<'a> Dispatch<'a> {
    asynchronous!(
        execute_async,
        execute_async_observed,
        AsyncAuthenticatedTransport,
        "Reserve immediately and return a Send future for a single execution.",
        Send,
        Sync
    );
    asynchronous!(
        execute_local_async,
        execute_local_async_observed,
        LocalAsyncAuthenticatedTransport,
        "Reserve immediately for execution with a local transport and clock."
    );

    pub(super) fn read(destination: Destination<'a>, request: ReadRequest<'a>) -> Self {
        Self {
            destination,
            authority: Authority::Read(Some(request)),
            delivery: Delivery::Unattempted,
        }
    }

    pub(super) fn confirmed(destination: Destination<'a>, permit: Permit<'a>) -> Self {
        Self {
            destination,
            authority: Authority::Confirmed(permit),
            delivery: Delivery::Unattempted,
        }
    }

    /// Last dispatch outcome. Checked HTTP is not proof of completed remote work.
    #[must_use]
    pub const fn delivery(&self) -> Delivery {
        self.delivery
    }

    /// Conclude a confirmed operation after an independent resource observation.
    /// Even proven non-application never grants a second send.
    pub fn reconcile(&mut self, resolution: Resolution) -> Result<(), ExecutionPermitError> {
        let Authority::Confirmed(permit) = &mut self.authority else {
            return Err(ExecutionPermitError::ReconciliationRequired);
        };
        permit.reconciliation()?.resolve(resolution);
        self.delivery = permit.delivery();
        Ok(())
    }

    fn reserve<'p>(
        &'p mut self,
        destination: Destination<'_>,
        clock: &(impl PermitClock + ?Sized),
    ) -> Result<(Reservation<'p, 'a>, &'p mut Delivery), Rejected> {
        if self.delivery != Delivery::Unattempted {
            return Err(Rejected::Authorization(ExecutionPermitError::Spent));
        }
        self.delivery = Delivery::Failed(DeliveryPhase::NotSent);
        if self.destination != destination {
            return Err(Rejected::Destination);
        }
        let reservation = match &mut self.authority {
            Authority::Read(slot) => Reservation::Read(slot),
            Authority::Confirmed(permit) => {
                Reservation::Confirmed(permit.begin(clock.now()).map_err(Rejected::Authorization)?)
            }
        };
        // The returned future can be dropped before its first poll. In that
        // case no later result is available to narrow this classification.
        self.delivery = Delivery::Failed(DeliveryPhase::PossiblySent);
        Ok((reservation, &mut self.delivery))
    }

    /// Perform one authenticated blocking execution against the exact client.
    pub fn execute_blocking<'b, T, C>(
        &mut self,
        client: &ControlClient<'_, T>,
        clock: &C,
        wall: WallClockTimestamp,
        body: &'b mut [u8],
        headers: &'b mut [u8],
    ) -> Result<Response<'b>, ExecuteError<T::Error>>
    where
        T: BlockingAuthenticatedTransport + BoundTransport,
        T::Error: DeliveryClassified,
        C: PermitClock + ?Sized,
    {
        sanitize_bytes(body);
        sanitize_bytes(headers);
        let (reservation, record) = self.reserve(client.destination(), clock)?;
        let mut provider = None;
        let observe =
            |view: TransportResponse<'_, '_>| provider = Some(ProviderError::decode(view, wall));
        let result = match reservation {
            Reservation::Read(read) => take_read(read)?
                .execute_blocking_observed(&client.transport, body, headers, observe)
                .map_err(|execution| ExecuteError::Read {
                    execution,
                    provider,
                }),
            Reservation::Confirmed(attempt) => attempt
                .execute_blocking_observed(clock, &client.transport, body, headers, observe)
                .map_err(|execution| ExecuteError::Permit {
                    execution,
                    provider,
                }),
        };
        finish(record, result, wall)
    }
}

fn take_read<'a>(slot: &mut Option<ReadRequest<'a>>) -> Result<ReadRequest<'a>, Rejected> {
    slot.take()
        .ok_or(Rejected::Authorization(ExecutionPermitError::Spent))
}

fn finish<'b, E: DeliveryClassified>(
    record: &mut Delivery,
    result: Result<CheckedResponseGuard<'b>, ExecuteError<E>>,
    wall: WallClockTimestamp,
) -> Result<Response<'b>, ExecuteError<E>> {
    let response = result.and_then(|guard| Response::new(guard, wall));
    *record = match &response {
        Ok(_) => Delivery::Checked,
        Err(error) => Delivery::Failed(error.delivery_phase()),
    };
    response
}
