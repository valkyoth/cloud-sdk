use super::access::{Attempt, dispatch_async};
use core::future::Future;

use crate::cost::CostApproval;
use cloud_sdk::{
    authentication::MAX_SCOPE_VALUE_BYTES,
    operation::PreparedRequest,
    transport::{
        AsyncStreamSource, AsyncTransferExecutor, BlockingStreamSource, BlockingTransferExecutor,
        BoundTransport, LocalAsyncStreamSource, LocalTransferExecutor, PreparedTransfer,
        RequestHeader, StreamFraming, StreamKind, StreamLimits, StreamPolicy, StreamSinkMode,
        TransferAuthorization, TransportFailure,
    },
};
use cloud_sdk_sanitization::SecretBuffer;

use super::{
    Access, Blob, Call, Client, Error, Failure, Operation, Repository, Upload,
    dispatch::Buffers,
    request::Action,
    response,
    source::{Check, Checked},
};

/// A proposed, source-bound upload step. The byte count, session and source
/// are fixed before confirmation. Mutations may incur storage charges.
#[must_use]
pub struct StreamWrite<'a, 's, T: ?Sized, S, R>(StreamCall<'a, 's, T, S, R>);

/// A confirmed, consumed-on-attempt direct transfer. Requires a registry login.
#[must_use]
pub struct StreamCall<'a, 's, T: ?Sized, S, R> {
    call: Call<'a, 's, T, R>,
    source: &'s mut S,
    check: Check,
    policy: StreamPolicy,
}

impl<'a, 's, T: ?Sized, S, R> StreamWrite<'a, 's, T, S, R> {
    /// Identifies this PATCH or PUT.
    #[must_use]
    pub fn operation(&self) -> Operation {
        self.0.call.operation()
    }

    /// Returns the exact project, namespace, origin and repository.
    #[must_use]
    pub const fn repository(&self) -> Repository<'a> {
        self.0.call.plan.repo
    }

    /// Declared framing and execution bounds for this source.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.0.policy
    }

    /// Accept the potential partial write and consume this attempt's cost
    /// review. Dispatch checks validity before the first source read.
    pub fn confirm_mutation_and_cost(
        mut self,
        approval: CostApproval<'s>,
    ) -> StreamCall<'a, 's, T, S, R> {
        self.0.call.approval = Some(approval);
        self.0
    }
}

fn policy(size: u64, limits: StreamLimits) -> Result<StreamPolicy, Error> {
    if size == 0 {
        return Err(Error::Range);
    }
    StreamPolicy::new(
        StreamKind::FiniteUpload,
        StreamFraming::Declared(size),
        StreamSinkMode::Direct,
        limits,
    )
    .map_err(|_| Error::Limit)
}

impl<'a, T: BoundTransport + ?Sized> Client<'a, T> {
    /// Stream one nonempty PATCH with an explicit length. A successful response
    /// advances the upload only after a checked EOF and exact server range.
    pub fn append_stream<'s, S>(
        &self,
        upload: Upload<'a>,
        length: u64,
        source: &'s mut S,
        limits: StreamLimits,
    ) -> Result<StreamWrite<'a, 's, T, S, Upload<'a>>, Error> {
        let policy = policy(length, limits)?;
        let mut chunk = upload.advance(self.repository(), length, false)?;
        let check = Check::new(&mut chunk.progress, length);
        let call = self.call(
            Action::Append(chunk.progress),
            chunk.target,
            chunk.range,
            &[],
            response::upload,
        );
        Ok(StreamWrite(StreamCall {
            call,
            source,
            check,
            policy,
        }))
    }

    /// Stream all remaining bytes in a closing PUT. For an empty close use
    /// [`Self::finish_upload`] with an empty slice.
    pub fn finish_stream<'s, S>(
        &self,
        upload: Upload<'a>,
        source: &'s mut S,
        limits: StreamLimits,
    ) -> Result<StreamWrite<'a, 's, T, S, Blob>, Error> {
        let expected = upload.expected();
        let length = expected
            .size
            .checked_sub(upload.offset())
            .ok_or(Error::Range)?;
        let policy = policy(length, limits)?;
        let mut chunk = upload.advance(self.repository(), length, true)?;
        let check = Check::new(&mut chunk.progress, length);
        let call = self.call(
            Action::Finish(expected),
            chunk.target,
            chunk.range,
            &[],
            response::published,
        );
        Ok(StreamWrite(StreamCall {
            call,
            source,
            check,
            policy,
        }))
    }
}

fn transfer<'r, T: BoundTransport + ?Sized, R>(
    call: &'r Call<'_, '_, T, R>,
    headers: &'r [RequestHeader<'r>],
    scratch: &'r mut [u8],
    access: &'r mut Attempt<'_, '_>,
    policy: StreamPolicy,
) -> Result<(PreparedRequest<'r>, PreparedTransfer<'r>, Buffers), Failure> {
    let (prepared, field, buffers) = call.prepare(headers, scratch, access)?;
    let transfer = PreparedTransfer::new(
        call.plan.repo.destination().identity(),
        prepared.transport_request(),
        TransferAuthorization::Authorization(field.ok_or(Failure::not_sent(Error::Binding))?),
        policy,
    )
    .map_err(|_| Failure::not_sent(Error::Policy))?;
    Ok((prepared, transfer, buffers))
}

fn completed<H>(check: &Check, result: Result<(), TransportFailure<H>>) -> Result<(), Failure> {
    result.map_err(|e| e.map(|_| check.failure.unwrap_or(Error::Transport)))?;
    if !check.complete || check.failure.is_some() {
        return Err(Failure::possibly_sent(
            check.failure.unwrap_or(Error::Source),
        ));
    }
    Ok(())
}

// Keep the checked request, neutral transfer and response in a single borrow
// scope in all three modes. No body bytes are copied into TransportRequest.
macro_rules! execute {
    ($this:ident, $access:ident, $scratch:ident, $method:ident, $local:literal $(, $wait:ident)?) => {{
        if $scratch.as_slice().is_empty() {
            return Err(Failure::not_sent(Error::Limit));
        }
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let approval = $this.call.approval.take();
        let headers = $this.call.plan.headers().map_err(Failure::not_sent)?;
        let (prepared, transfer,mut buffers) = transfer(&$this.call, &headers, &mut audience, $access, $this.policy)?;
        let mut response = buffers.response();
        let mut source = Checked::<_, $local>($this.source, &mut $this.check);
        $this.call.authorize_cost(approval, prepared)?;
        let result = $this.call.transport.$method(
            transfer, prepared.raw_response_policy(), &mut source,
            $scratch.as_mut_slice(), response.writer(),
        )$(.$wait)?;
        completed(&$this.check, result)?;
        let (facts, checked) = response::admit(&$this.call.plan, prepared, response)?;
        if let Action::Append(progress) = &mut $this.call.plan.action {
            progress.hash = $this.check.hash;
        }
        $this.call.finish(facts, checked)
    }};
}

impl<T: ?Sized, S, R> StreamCall<'_, '_, T, S, R> {
    /// Stream one authenticated entity through the neutral blocking executor.
    pub fn execute_blocking(mut self, access: Access<'_>, scratch: &mut [u8]) -> Result<R, Failure>
    where
        T: BlockingTransferExecutor,
        S: BlockingStreamSource,
    {
        let mut storage = SecretBuffer::new(scratch);
        access.dispatch(|login| execute!(self, login, storage, upload_prepared, false))
    }

    /// Stream one authenticated entity through the neutral Send executor.
    /// The caller's scratch is cleared even on an unpolled drop.
    pub fn execute_async<'op>(
        mut self,
        access: Access<'op>,
        scratch: &'op mut [u8],
    ) -> impl Future<Output = Result<R, Failure>> + Send + 'op
    where
        Self: 'op,
        T: AsyncTransferExecutor,
        S: AsyncStreamSource + Send,
        R: Send,
    {
        let mut storage = SecretBuffer::new(scratch);
        async move {
            dispatch_async!(access, |login| {
                execute!(self, login, storage, upload_prepared, false, await)
            })
        }
    }

    /// Local asynchronous equivalent, including non-Send sources.
    pub fn execute_local_async<'op>(
        mut self,
        access: Access<'op>,
        scratch: &'op mut [u8],
    ) -> impl Future<Output = Result<R, Failure>> + 'op
    where
        Self: 'op,
        T: LocalTransferExecutor,
        S: LocalAsyncStreamSource,
    {
        let mut storage = SecretBuffer::new(scratch);
        async move {
            dispatch_async!(access, |login| {
                execute!(self, login, storage, upload_prepared_local, true, await)
            })
        }
    }
}
