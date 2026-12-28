use super::*;

macro_rules! step{
    ($name:ident,$method:ident,$transport:ident,$doc:literal $(,$async:ident, $await:ident)? $(; $sync:ident)?)=>{
        #[doc=$doc]
        pub $($async)? fn $name<C>(
            &mut self, clock:&C,
            wall:WallClockTimestamp, body:&mut [u8],headers:&mut [u8],
        )->core::result::Result<JobObservation,JobWatchError<T::Error>>
        where T:$transport $(+$sync)?, T::Error:DeliveryClassified, C: Fn()->MonotonicInstant $(+$sync)?{
            sanitize_bytes(body);
            sanitize_bytes(headers);
            // Take before calling the clock and transport. A drop in flight,
            // unwind or failed observation ends the local wait without retry.
            let mut poller=self.poller.take().ok_or(JobWatchError::Before(ActionPollError::Terminal))?;
            match poller.next_request(PollControl::Continue,clock()).map_err(JobWatchError::Before)?{
                PollRequestStep::Delay(duration)=>{
                    self.poller=Some(poller);
                    return Ok(JobObservation::Delay(duration));
                }
                PollRequestStep::TimedOut=>return Err(JobWatchError::Before(ActionPollError::ElapsedBudgetExceeded)),
                PollRequestStep::Cancelled=>return Err(JobWatchError::Before(ActionPollError::Terminal)),
                PollRequestStep::Request=>{}
            }
            let response=self.client.$method(&self.request,self.intent,wall,body,headers)$(.$await)?
               .map_err(JobWatchError::Call)?;
            self.observe(poller,response,clock())
        }
    };
}

impl<T: BoundTransport, O: Operation> JobWatch<'_, T, O> {
    /// True after cancellation, error, timeout or a terminal response.
    #[must_use]
    pub const fn stopped(&self) -> bool {
        self.poller.is_none()
    }

    /// Cancel only this local wait. This method never sends a stop request.
    pub fn cancel(&mut self) {
        self.poller = None;
    }

    step!(
        poll_blocking,
        read_blocking,
        BlockingAuthenticatedTransport,
        "Check the schedule and make at most one read. Sample a trusted monotonic clock before and after the call."
    );
    step!(poll_async,read_async,AsyncAuthenticatedTransport,
        "Send-capable equivalent of [`Self::poll_blocking`].",async,await;Sync);
    step!(
        poll_local_async,
        read_local_async,
        LocalAsyncAuthenticatedTransport,
        "Executor-local equivalent of [`Self::poll_blocking`].",
        async,
        await
    );

    fn observe<E>(
        &mut self,
        mut poller: ActionPoller,
        response: ControlResponse<O>,
        now: MonotonicInstant,
    ) -> core::result::Result<JobObservation, JobWatchError<E>> {
        let (state, outcome) =
            (self.check)(&response, self.parent, self.created).map_err(JobWatchError::Identity)?;
        let observed = poller
            .observe(
                update(state, outcome),
                ProgressObservation::Unavailable,
                None,
                ProviderTimeObservation::default(),
                now,
                &mut self.backoff,
            )
            .map_err(|error| match error {
                ActionObserveError::Driver(err) => JobWatchError::After(err),
                ActionObserveError::Backoff(never) => match never {},
            })?;
        match observed {
            ActionPollStep::Complete => Ok(JobObservation::Succeeded),
            ActionPollStep::Failed(why) => Ok(why),
            ActionPollStep::Delay(duration) => {
                // Wall-clock provider directives cannot be projected into
                // opaque caller ticks. Return control instead of under-waiting.
                if let Some(after) = response.metadata().retry_after {
                    return Err(JobWatchError::ProviderDelay(after));
                }
                self.poller = Some(poller);
                Ok(JobObservation::Delay(duration))
            }
        }
    }
}
