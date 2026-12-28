use super::*;

macro_rules! step {
    ($name:ident,$read:ident,$transport:ident,$doc:literal $(,$async:ident, $await:ident)? $(; $sync:ident)?)=>{
        #[doc=$doc]
        pub $($async)? fn $name(
            &mut self, wall:WallClockTimestamp, body:&mut [u8], headers:&mut [u8],
        )->core::result::Result<Option<ControlResponse<O>>,PageError<T::Error>>
        where T:$transport $(+$sync)?, T::Error: DeliveryClassified {
            sanitize_bytes(body);
            sanitize_bytes(headers);
            let Some(pending)=self.driver.next(self.scope).map_err(PageError::Before)? else{return Ok(None)};
            let response={
                let request=pending.record(&self.selection).map_err(PageError::Contract)?;
                let cap=body.len().min(pending.remaining());
                let limited=body.get_mut(..cap).ok_or(PageError::Before(ProgressError::ByteBudget))?;
                self.client.$read(&request,self.intent,wall,limited,headers)$(.$await)?.map_err(PageError::Call)?
            };
            pending.accept(self.scope,self.limits,&response)?;
            Ok(Some(response))
        }
    };
}

impl<T: BoundTransport, O: Operation> ReadPager<'_, T, O> {
    /// Returns only accepted progress.
    #[must_use]
    pub const fn progress(&self) -> PageProgress {
        match &self.driver {
            Driver::Numbered(p) => p.progress(),
            Driver::Cursor(p) => p.progress(),
        }
    }
    /// Permanently stop, erasing active cursor state and history.
    pub fn cancel(&mut self) {
        match &mut self.driver {
            Driver::Numbered(p) => p.cancel(),
            Driver::Cursor(p) => p.cancel(),
        }
    }

    step!(
        next_blocking,
        read_blocking,
        BlockingAuthenticatedTransport,
        "Fetch one checked page or return `None` after completion. No automatic retries."
    );
    step!(next_async,read_async,AsyncAuthenticatedTransport,
        "Send-capable equivalent of [`Self::next_blocking`].",async,await;Sync);
    step!(
        next_local_async,
        read_local_async,
        LocalAsyncAuthenticatedTransport,
        "Local equivalent of [`Self::next_blocking`].",
        async,
        await
    );
}
