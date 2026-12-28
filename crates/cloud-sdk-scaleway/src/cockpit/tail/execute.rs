use super::{
    opening::{Opening, reserve},
    window::Window,
    *,
};
use cloud_sdk::transport::MAX_HEADER_VALUE_BYTES;
use cloud_sdk_sanitization::sanitize_bytes;
use core::{
    future::{Future, poll_fn},
    pin::pin,
    task::Poll,
};

async fn monitored<T>(
    future: impl Future<Output = T>,
    mut check: impl FnMut() -> Result<(), Error>,
) -> Result<T, Error> {
    let mut future = pin!(future);
    poll_fn(|cx| {
        if let Err(cause) = check() {
            return Poll::Ready(Err(cause));
        }
        future.as_mut().poll(cx).map(Ok)
    })
    .await
}

impl Permit<'_, '_> {
    fn check(&self, window: &Window, now: Observation) -> Result<(), Error> {
        window.check(now, false)?;
        // Do not pin the generation busy across the stream. Honor rotation,
        // lockout and revocation on every read, wake and visitor boundary.
        reserve(self.credential, self.prepared.source, now)?.complete();
        Ok(())
    }

    fn allowance(&self, deadline: Deadline) -> Option<Allowance> {
        let limits = self.prepared.limits;
        let progress = self.record.progress;
        let frames = limits.frames.checked_sub(progress.frames)?;
        let wire_bytes = limits.wire_bytes.checked_sub(progress.wire_bytes)?;
        if frames == 0
            || wire_bytes < 2
            || progress.lines.checked_add(progress.reported_drops)? >= limits.entries
            || progress.lines >= usize::from(self.prepared.limit)
        {
            return None;
        }
        Some(Allowance {
            deadline,
            frames,
            wire_bytes,
        })
    }

    fn account(&mut self, packet: Packet, budget: Allowance, cap: usize) -> Result<(), Error> {
        let payload = match packet.incoming {
            Incoming::Text(len) => len,
            _ => 0,
        };
        if packet.frames > budget.frames || packet.wire_bytes > budget.wire_bytes || payload > cap {
            return Err(Error::Limit);
        }
        let minimum = packet
            .frames
            .checked_mul(2)
            .and_then(|n| n.checked_add(payload))
            .ok_or(Error::Limit)?;
        if packet.frames == 0 || packet.wire_bytes < minimum {
            return Err(Error::Protocol);
        }
        let p = &mut self.record.progress;
        p.frames = p.frames.checked_add(packet.frames).ok_or(Error::Limit)?;
        p.wire_bytes = p
            .wire_bytes
            .checked_add(packet.wire_bytes)
            .ok_or(Error::Limit)?;
        if matches!(packet.incoming, Incoming::Text(_)) {
            p.received = p.received.checked_add(1).ok_or(Error::Limit)?;
        }
        Ok(())
    }

    fn accept(
        &mut self,
        bytes: &[u8],
        window: &Window,
        clock: &impl Fn() -> Observation,
        visit: &mut impl FnMut(&Event) -> Flow,
    ) -> Result<Flow, Error> {
        let (event, count) = self.prepared.decode(bytes, self.record.progress)?;
        let p = &mut self.record.progress;
        p.checked = p.checked.checked_add(1).ok_or(Error::Limit)?;
        p.reported_drops = p
            .reported_drops
            .checked_add(event.dropped_entries.len())
            .ok_or(Error::Limit)?;
        self.check(window, clock())?;
        let decision = visit(&event);
        if decision == Flow::Reject {
            return Err(Error::Consumer);
        }
        let p = &mut self.record.progress;
        p.accepted = p.accepted.checked_add(1).ok_or(Error::Limit)?;
        p.lines = p.lines.checked_add(count).ok_or(Error::Limit)?;
        self.check(window, clock())?;
        Ok(decision)
    }

    fn finish(&mut self, outcome: Result<Stop, Error>) -> Result<Report, Error> {
        self.record.outcome = outcome;
        outcome.map(|_| *self.record)
    }
}

macro_rules! wait {
    (blocking, $operation:expr, $check:expr) => {
        $operation
    };
    (suspended, $operation:expr, $check:expr) => {
        monitored($operation, $check).await?
    };
}

// The same sequencing and drop guards span blocking calls and suspended futures.
macro_rules! drive {
    ($mode:ident, $connect:ident, $read:ident, $permit:ident, $connector:ident,
        $clock:ident, $scratch:ident, $visit:ident) => {{
        let cap = $permit.prepared.limits.message_bytes;
        let output = $scratch.as_mut_slice().get_mut(..cap).ok_or(Error::Limit)?;
        let first = $clock();
        let window = Window::new(&$permit, first)?;
        let mut host = [0; 253];
        let source = $permit.prepared.source;
        let endpoint = source.endpoint(&mut host)?;
        if $connector.endpoint() != Some(endpoint) {
            return Err(Error::Scope);
        }

        let mut live = {
            let dispatch = reserve($permit.credential, source, first)?;
            let mut opening = Opening::new(dispatch, $permit.record);
            let mut bytes = [0; MAX_HEADER_VALUE_BYTES];
            let mut secret = SecretBuffer::new(&mut bytes);
            let request =
                opening.request(&$clock, &window, endpoint, &$permit.prepared, &mut secret)?;
            let result = wait!($mode, $connector.$connect(request), || window
                .check($clock(), false));
            opening.finish(result, endpoint)?
        };
        loop {
            if live.0.endpoint() != Some(endpoint) {
                return Err(Error::Scope);
            }
            $permit.check(&window, $clock())?;
            let Some(budget) = $permit.allowance(window.deadline) else {
                break Ok(Stop::Limit);
            };
            let capacity = cap.min(budget.wire_bytes);
            let buf = output.get_mut(..capacity).ok_or(Error::Limit)?;
            sanitize_bytes(buf);
            let packet = wait!($mode, live.0.$read(budget, buf), || $permit
                .check(&window, $clock()))?;
            $permit.account(packet, budget, capacity)?;
            if live.0.endpoint() != Some(endpoint) {
                return Err(Error::Scope);
            }
            $permit.check(&window, $clock())?;
            match packet.incoming {
                Incoming::Binary => return Err(Error::Binary),
                Incoming::Closed => break Ok(Stop::Closed),
                Incoming::Control => {}
                Incoming::Text(len) => {
                    let bytes = buf.get(..len).ok_or(Error::Limit)?;
                    let action = $permit.accept(bytes, &window, &$clock, &mut $visit)?;
                    if action == Flow::Stop {
                        break Ok(Stop::Consumer);
                    }
                }
            }
        }
    }};
}

impl Permit<'_, '_> {
    /// Consume this permit. A blocking adapter must independently enforce
    /// deadlines and cancellation while inside its own I/O calls.
    pub fn execute_blocking(
        mut self,
        connector: &impl BlockingConnector,
        clock: impl Fn() -> Observation,
        scratch: &mut [u8],
        mut visit: impl FnMut(&Event) -> Flow,
    ) -> Result<Report, Error> {
        let mut storage = SecretBuffer::new(scratch);
        let result = (|| {
            drive!(
                blocking, connect, read, self, connector, clock, storage, visit
            )
        })();
        self.finish(result)
    }

    /// Consume once, including if never polled. Wake or drop promptly on
    /// cancellation. Inspect the retained report after dropping the future.
    pub fn execute_async(
        mut self,
        connector: &impl AsyncConnector,
        clock: impl Fn() -> Observation + Send + Sync,
        scratch: &mut [u8],
        mut visit: impl FnMut(&Event) -> Flow + Send,
    ) -> impl Future<Output = Result<Report, Error>> + Send {
        let mut storage = SecretBuffer::new(scratch);
        async move {
            let result = async {
                drive!(
                    suspended,
                    connect_async,
                    read_async,
                    self,
                    connector,
                    clock,
                    storage,
                    visit
                )
            }
            .await;
            self.finish(result)
        }
    }

    /// As [Self::execute_async], without a Send requirement for the connector,
    /// clock, visitor or future.
    pub fn execute_local_async(
        mut self,
        connector: &impl LocalConnector,
        clock: impl Fn() -> Observation,
        scratch: &mut [u8],
        mut visit: impl FnMut(&Event) -> Flow,
    ) -> impl Future<Output = Result<Report, Error>> {
        let mut storage = SecretBuffer::new(scratch);
        async move {
            let result = async {
                drive!(
                    suspended,
                    connect_local_async,
                    read_local_async,
                    self,
                    connector,
                    clock,
                    storage,
                    visit
                )
            }
            .await;
            self.finish(result)
        }
    }
}
