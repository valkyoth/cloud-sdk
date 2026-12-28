use super::{source::Source, *};
use cloud_sdk::transport::{
    AsyncStreamSource, AsyncTransferExecutor, BlockingStreamSource, BlockingTransferExecutor,
    ContentType, LocalAsyncStreamSource, LocalTransferExecutor, MediaType, RawResponsePolicy,
    ResponseBuffer, ResponseMediaPolicy, StatusCode,
};
use core::future::Future;

const ERROR_BYTES: usize = 1024;

fn response_policy<'a>(
    errors: &'a [MediaType<'a>],
) -> Result<RawResponsePolicy<'a>, ArchiveFailure> {
    RawResponsePolicy::new(
        0,
        ERROR_BYTES,
        ResponseMediaPolicy::Optional(&[MediaType::OCTET_STREAM]),
        ResponseMediaPolicy::Optional(errors),
        &[],
        1,
    )
    .map_err(|_| TransportFailure::not_sent(ArchiveError::Headers))
}

fn completed<S, const LOCAL: bool, E>(
    source: &Source<'_, S, LOCAL>,
    response: &ResponseBuffer<'_>,
    result: Result<(), TransportFailure<E>>,
) -> Result<(), ArchiveFailure> {
    result.map_err(|error| error.map(|_| source.failure.unwrap_or(ArchiveError::Transport)))?;
    if !source.complete || source.failure.is_some() {
        return Err(TransportFailure::possibly_sent(
            source.failure.unwrap_or(ArchiveError::Source),
        ));
    }
    response
        .with_response(|reply| {
            if reply.status() != StatusCode::OK
                || !reply.body().is_empty()
                || !reply
                    .content_type()
                    .is_ok_and(|media| media.is_none_or(|m| m.matches(MediaType::OCTET_STREAM)))
            {
                return Err(TransportFailure::response_started_with_status(
                    reply.status(),
                    ArchiveError::Response,
                ));
            }
            Ok(())
        })
        .map_err(|_| TransportFailure::response_started(ArchiveError::Response))?
}

// One wire profile for all three executors. The adapter owns Host,
// Content-Length and identity coding. The ZIP is never a buffered body.
macro_rules! upload {
    ($call:ident, $executor:ident, $clock:ident, $scratch:ident, $local:literal, $send:ident $(, $wait:ident)?) => {{
        let headers = [RequestHeader::content_type(
            ContentType::new(OCTET).map_err(|_| TransportFailure::not_sent(ArchiveError::Headers))?,
        )];
        let media = [
            MediaType::new("application/xml").map_err(|_| TransportFailure::not_sent(ArchiveError::Headers))?,
            MediaType::new("text/xml").map_err(|_| TransportFailure::not_sent(ArchiveError::Headers))?,
            MediaType::TEXT_PLAIN,
        ];
        let policy = response_policy(&media)?;
        let mut bytes = [0; ERROR_BYTES];
        let mut metadata = [0; 256];
        let mut response = ResponseBuffer::new(&mut bytes, ERROR_BYTES, &mut metadata);
        let mut source = Source::<_, $local>::new($call.source, $call.review.bytes, &$call.sha256);
        let mut target = [0; MAX_TARGET];
        let mut target = SecretBuffer::new(&mut target);
        let transfer = $call.review.transfer($executor, $clock, &$scratch, &mut target, &headers)?;
        let result = $executor.$send(transfer, policy, &mut source,
            $scratch.as_mut_slice(), response.writer())$(.$wait)?;
        completed(&source, &response, result)
    }};
}

impl<S> ArchiveUpload<'_, '_, S> {
    /// Return the charge decision attached to this one upload.
    #[must_use]
    pub const fn cost(&self) -> ArchiveCost {
        self.cost
    }

    /// Stream one PUT. A failed attempt can still change remote staged code.
    pub fn execute_blocking(
        self,
        executor: &impl BlockingTransferExecutor,
        clock: &(impl PermitClock + ?Sized),
        bytes: &mut [u8],
    ) -> Result<(), ArchiveFailure>
    where
        S: BlockingStreamSource,
    {
        let mut storage = scratch(bytes);
        upload!(self, executor, clock, storage, false, upload_prepared)
    }

    /// Consume approval immediately. Sample the clock at dispatch on first poll.
    /// Drop clears scratch even when the future has never been polled.
    pub fn execute_async<'op>(
        self,
        executor: &'op impl AsyncTransferExecutor,
        clock: &'op (impl PermitClock + Sync + ?Sized),
        bytes: &'op mut [u8],
    ) -> impl Future<Output = Result<(), ArchiveFailure>> + Send + 'op
    where
        Self: 'op,
        S: AsyncStreamSource + Send,
    {
        let mut storage = scratch(bytes);
        async move {
            upload!(
                self,
                executor,
                clock,
                storage,
                false,
                upload_prepared,
                await
            )
        }
    }

    /// Consume approval for a local asynchronous PUT, including non-Send sources.
    pub fn execute_local_async<'op>(
        self,
        executor: &'op impl LocalTransferExecutor,
        clock: &'op (impl PermitClock + ?Sized),
        bytes: &'op mut [u8],
    ) -> impl Future<Output = Result<(), ArchiveFailure>> + 'op
    where
        Self: 'op,
        S: LocalAsyncStreamSource,
    {
        let mut storage = scratch(bytes);
        async move {
            upload!(
                self,
                executor,
                clock,
                storage,
                true,
                upload_prepared_local,
                await
            )
        }
    }
}
