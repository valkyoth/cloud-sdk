use super::{Error, Failure, Proposal, Receipt, Submission, batch::Storage, request, response};
use crate::credentials::{CredentialDispatch, CredentialSnapshot, ProductToken};
use crate::workflow::OperationPolicy;
use cloud_sdk::{
    Method,
    authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    operation::PreparedRequest,
    rate_limit::WallClockTimestamp,
    transport::{
        AsyncStreamSource, AsyncTransferExecutor, BlockingStreamSource, BlockingTransferExecutor,
        BoundTransport, DeliveryPhase, HeaderValue, LocalTransferExecutor, MAX_HEADER_VALUE_BYTES,
        MAX_RESPONSE_HEADER_BYTES, PreparedTransfer, ResponseBuffer, StatusCode, StreamRead,
        StreamReplayability, TransferAuthorization,
    },
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::future::Future;

struct Body<'a> {
    remaining: &'a [u8],
    complete: bool,
}

impl BlockingStreamSource for Body<'_> {
    type Error = Error;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead, Error> {
        if self.complete {
            return Err(Error::Policy);
        }
        if self.remaining.is_empty() {
            self.complete = true;
            return Ok(StreamRead::End);
        }
        let n = out.len().min(self.remaining.len());
        if n == 0 {
            return Err(Error::Limit);
        }
        let (prefix, rest) = self.remaining.split_at(n);
        out.get_mut(..n)
            .ok_or(Error::Limit)?
            .copy_from_slice(prefix);
        self.remaining = rest;
        Ok(StreamRead::Chunk(n))
    }
}

impl AsyncStreamSource for Body<'_> {
    type Error = Error;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'a>(&'a mut self, out: &'a mut [u8]) -> Result<StreamRead, Error> {
        BlockingStreamSource::read_chunk(self, out)
    }
}

fn authorize<'a>(
    call: &Proposal<'a, impl BoundTransport + ?Sized>,
    request: PreparedRequest<'a>,
    dispatch: &mut CredentialDispatch<'_, ProductToken>,
    now: CredentialTimestamp,
    staging: &'a mut SecretBuffer<'_>,
) -> Result<PreparedTransfer<'a>, Error> {
    let destination = call.source.destination();
    destination
        .verify_transport(call.transport)
        .map_err(|_| Error::Binding)?;
    let len = dispatch.with_material(now, |token| {
        token.with_token(|bytes| {
            let field = staging
                .as_mut_slice()
                .get_mut(..bytes.len())
                .ok_or(Error::Limit)?;
            field.copy_from_slice(bytes);
            Ok::<_, Error>(bytes.len())
        })
    })??;
    let token = staging
        .as_slice()
        .get(..len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .ok_or(Error::Policy)?;
    let authorization = TransferAuthorization::Named {
        name: "X-Token",
        value: HeaderValue::new(token).map_err(|_| Error::Policy)?,
    };
    PreparedTransfer::new(
        destination.identity(),
        request.transport_request(),
        authorization,
        call.policy,
    )
    .map_err(|_| Error::Policy)
}

fn classify(
    dispatch: CredentialDispatch<'_, ProductToken>,
    result: Result<Receipt, Failure>,
) -> Result<Receipt, Failure> {
    match &result {
        Ok(_) => dispatch.complete(),
        Err(e) if e.phase() == DeliveryPhase::NotSent => dispatch.complete(),
        Err(e) => match e.observed_status().map(StatusCode::get) {
            Some(401 | 403) => {
                if let Err(cause) = dispatch.reject() {
                    return Err((*e).map(|_| Error::Credential(cause)));
                }
            }
            Some(200..) => dispatch.complete(),
            // No final status: dropping the dispatch retires its generation.
            _ => {}
        },
    }
    result
}

// The first poll admits one generation. Keep the guard across the executor
// and acknowledgment, dropping it closed on cancellation or unknown delivery.
macro_rules! execute {
    ($this:ident, $snapshot:ident, $clock:ident, $scratch:ident, $method:ident $(,$wait:ident)?) => {{
        let not_sent = Failure::not_sent;
        if $scratch.as_slice().is_empty() {
            return Err(not_sent(Error::Limit));
        }
        sanitize_bytes($scratch.as_mut_slice());
        let proposal = &$this.proposal;
        let source = proposal.source;
        source.destination().verify_transport(proposal.transport).map_err(|_| not_sent(Error::Binding))?;
        let batch = &proposal.batch;
        let operation = batch.format().operation();
        let policy = OperationPolicy::new(
            source.destination().service(), operation.id(), Method::Post,
            request::metadata().map_err(not_sent)?,
        );
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let headers = request::headers(batch.format()).map_err(not_sent)?;
        let prepared = request::prepare(source,operation,&headers,&mut audience)
            .map_err(not_sent)?;
        let mut binding = [0; MAX_SCOPE_VALUE_BYTES];
        let scope = source.credential_scope(&mut binding).map_err(not_sent)?;
        if prepared.authentication_policy() != scope.authentication_policy() {
            return Err(not_sent(Error::Binding));
        }
        let mut storage = Storage::new(request::RESPONSE_BYTES).map_err(not_sent)?;
        let mut fields = Storage::new(MAX_RESPONSE_HEADER_BYTES).map_err(not_sent)?;
        let mut response = ResponseBuffer::new(&mut storage.0, request::RESPONSE_BYTES, &mut fields.0);
        let mut body = Body { remaining: batch.bytes(), complete: false };
        let (now,wall) = $clock();
        let mut dispatch = $snapshot.reserve_dispatch(scope,now).map_err(|e| not_sent(Error::Credential(e)))?;
        let result = {
            let mut field = [0; MAX_HEADER_VALUE_BYTES];
            let mut field = SecretBuffer::new(&mut field);
            let transfer = authorize(proposal,prepared,&mut dispatch,now,&mut field)
                .and_then(|transfer| {
                    $this.approval.spend(policy, source.destination(), prepared)
                        .map_err(Error::Cost)?;
                    Ok(transfer)
                });
            match transfer {
                Err(error) => Err(not_sent(error)),
                Ok(transfer) => {
                    let result = proposal.transport.$method(
                        transfer,prepared.raw_response_policy(),&mut body,
                        $scratch.as_mut_slice(),response.writer(),
                    )$(.$wait)?;
                    match result {
                        Err(e) => Err(response::transport(e)),
                        Ok(()) => response::admit(source,batch,prepared,response,wall,body.complete),
                    }
                }
            }
        };
        classify(dispatch,result)
    }};
}

impl<T: ?Sized> Submission<'_, T> {
    /// Dispatch synchronously. The clock callback provides the monotonic
    /// credential timestamp and wall time for interpreting Retry-After.
    pub fn execute_blocking(
        self,
        snapshot: &CredentialSnapshot<'_, ProductToken>,
        clock: impl FnOnce() -> (CredentialTimestamp, WallClockTimestamp),
        scratch: &mut [u8],
    ) -> Result<Receipt, Failure>
    where
        T: BlockingTransferExecutor,
    {
        let mut storage = SecretBuffer::new(scratch);
        execute!(self, snapshot, clock, storage, upload_prepared)
    }

    /// Dispatch on a Send executor. Scratch is wiped even on unpolled drop.
    pub fn execute_async<'a>(
        self,
        snapshot: &'a CredentialSnapshot<'a, ProductToken>,
        clock: impl FnOnce() -> (CredentialTimestamp, WallClockTimestamp) + Send + 'a,
        scratch: &'a mut [u8],
    ) -> impl Future<Output = Result<Receipt, Failure>> + Send + 'a
    where
        Self: 'a,
        T: AsyncTransferExecutor,
    {
        let mut storage = SecretBuffer::new(scratch);
        async move { execute!(self, snapshot, clock, storage, upload_prepared, await) }
    }

    /// Local future variant. No runtime, Send bound or implicit clock.
    pub fn execute_local_async<'a>(
        self,
        snapshot: &'a CredentialSnapshot<'a, ProductToken>,
        clock: impl FnOnce() -> (CredentialTimestamp, WallClockTimestamp) + 'a,
        scratch: &'a mut [u8],
    ) -> impl Future<Output = Result<Receipt, Failure>> + 'a
    where
        Self: 'a,
        T: LocalTransferExecutor,
    {
        let mut storage = SecretBuffer::new(scratch);
        async move { execute!(self, snapshot, clock, storage, upload_prepared_local, await) }
    }
}
