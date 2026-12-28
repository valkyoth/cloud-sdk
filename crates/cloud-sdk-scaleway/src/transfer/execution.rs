use super::{
    DataError, DataTransfer, DownloadFailure, TransferFailure, UploadFailure, dispatch::Direction,
    error::not_sent,
};
use alloc::vec::Vec;
use cloud_sdk::{
    authentication::CredentialTimestamp,
    operation::{CheckedResponseGuard, PreparedRequest, ResponsePolicyError},
    transport::{
        AsyncStreamSink, AsyncStreamSource, AsyncTransferExecutor, BlockingStreamSink,
        BlockingStreamSource, BlockingTransferExecutor, LocalAsyncStreamSink,
        LocalAsyncStreamSource, LocalTransferExecutor, MAX_HEADER_VALUE_BYTES, ResponseBuffer,
        StreamCompletion, StreamOutcome, StreamPartialState, TransportFailure,
    },
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::future::Future;

fn scratch(bytes: &mut [u8]) -> SecretBuffer<'_> {
    sanitize_bytes(bytes);
    SecretBuffer::new(bytes)
}

fn checked<'b, H>(
    request: PreparedRequest<'_>,
    output: ResponseBuffer<'b>,
    result: Result<(), TransportFailure<H>>,
) -> Result<CheckedResponseGuard<'b>, UploadFailure<H>> {
    result.map_err(|error| error.map(TransferFailure::Execution))?;
    let status = output.with_response(|value| value.status()).map_err(|_| {
        TransportFailure::response_started(TransferFailure::Response(
            ResponsePolicyError::UncommittedResponse,
        ))
    })?;
    request.validate_response(output).map_err(|error| {
        TransportFailure::response_started_with_status(status, TransferFailure::Response(error))
    })
}

// Until the neutral executor accepts the sink we own abort, including
// preflight failure and dropping a future before its first poll.
struct PendingSink<'a, D> {
    sink: &'a mut D,
    abort: Option<fn(&mut D, StreamPartialState)>,
}

impl<'a, D> PendingSink<'a, D> {
    fn new(
        sink: &'a mut D,
        abort: fn(&mut D, StreamPartialState),
        outcome: &mut StreamOutcome,
    ) -> Self {
        *outcome = StreamOutcome::new();
        Self {
            sink,
            abort: Some(abort),
        }
    }

    fn handoff(&mut self) -> &mut D {
        self.abort = None;
        self.sink
    }
}

impl<D> Drop for PendingSink<'_, D> {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort(self.sink, StreamPartialState::Clean);
        }
    }
}

// Keep the generation exclusively reserved across the entire trusted call.
// Classify every normal return, including errors before I/O, only after the
// temporary header and signature owners have gone out of scope.
macro_rules! execute {
    ($call:ident, $client:ident, $now:ident, $direction:ident, $scratch:ident, |$wire:ident, $body:ident| $io:block) => {{
        if $scratch.as_slice().is_empty() {
            return Err(not_sent(DataError::Stream));
        }
        let mut guard = $call
            .reserve($client, $now, Direction::$direction)
            .map_err(not_sent)?;
        let result = 'dispatch: {
            let mut field = [0; MAX_HEADER_VALUE_BYTES];
            let mut field = SecretBuffer::new(&mut field);
            let mut proof = match guard.prepare($call.request, $now, &mut field) {
                Ok(proof) => proof,
                Err(error) => break 'dispatch Err(not_sent(error)),
            };
            let mut fields = Vec::new();
            let ($wire, $body) = match proof.open(&$call, $client, &mut fields) {
                Ok(prepared) => prepared,
                Err(error) => break 'dispatch Err(not_sent(error)),
            };
            $io
        };
        guard.finish(result)
    }};
}

impl DataTransfer<'_> {
    /// Uploads a non-replayable external source for a token-authenticated
    /// operation with an empty prepared body and a fixed stream length.
    pub fn upload_blocking<'b, T: BlockingTransferExecutor, S: BlockingStreamSource>(
        self,
        client: &T,
        now: CredentialTimestamp,
        source: &mut S,
        bytes: &mut [u8],
        mut response: ResponseBuffer<'b>,
    ) -> Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>> {
        let mut scratch = scratch(bytes);
        execute!(self, client, now, External, scratch, |wire, _body| {
            let result = client.upload_prepared(
                wire,
                self.request.raw_response_policy(),
                source,
                scratch.as_mut_slice(),
                response.writer(),
            );
            checked(self.request, response, result)
        })
    }

    /// Uploads only the immutable prepared body, optionally signed or encoded
    /// by the explicit streaming signature profile.
    pub fn upload_body_blocking<'b, T: BlockingTransferExecutor>(
        self,
        client: &T,
        now: CredentialTimestamp,
        bytes: &mut [u8],
        mut response: ResponseBuffer<'b>,
    ) -> Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>> {
        let mut scratch = scratch(bytes);
        execute!(self, client, now, PreparedBody, scratch, |wire, body| {
            let mut body = body;
            let result = client.upload_prepared(
                wire,
                self.request.raw_response_policy(),
                &mut body,
                scratch.as_mut_slice(),
                response.writer(),
            );
            checked(self.request, response, result)
        })
    }

    /// Downloads a complete object into a transactional sink. The trusted
    /// sink must verify any product-specific digest before publishing.
    pub fn download_blocking<T: BlockingTransferExecutor, D: BlockingStreamSink>(
        self,
        client: &T,
        now: CredentialTimestamp,
        sink: &mut D,
        bytes: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<T::Error, D::Error>> {
        let mut scratch = scratch(bytes);
        let mut sink = PendingSink::new(sink, D::abort, outcome);
        execute!(self, client, now, Download, scratch, |wire, _body| {
            client
                .download_prepared(wire, sink.handoff(), scratch.as_mut_slice(), outcome)
                .map_err(|error| error.map(TransferFailure::Execution))
        })
    }
}

macro_rules! asynchronous {
    ($executor:ident, $source:ident, $sink:ident, $abort:ident, $upload:ident, $body:ident,
     $download:ident, $send_upload:ident, $send_download:ident $(, $send:ident)?) => {
        impl<'a> DataTransfer<'a> {
            /// One asynchronous upload from a caller-owned source. The token
            /// generation is held across I/O and response classification.
            pub fn $upload<'w, 'b: 'w, T: $executor, S: $source $(+ $send)?>(
                self, client: &'w T, now: CredentialTimestamp, source: &'w mut S, bytes: &'w mut [u8],
                mut response: ResponseBuffer<'b>,
            ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>>> $(+ $send)? + 'w
            where 'a: 'w {
                let mut scratch = scratch(bytes);
                async move {
                    execute!(self, client, now, External, scratch, |wire, _body| {
                        let result = client.$send_upload(wire, self.request.raw_response_policy(), source,
                            scratch.as_mut_slice(), response.writer()).await;
                        checked(self.request, response, result)
                    })
                }
            }

            /// One asynchronous upload from the original prepared bytes or
            /// their explicit signed stream. No replacement source is accepted.
            pub fn $body<'w, 'b: 'w, T: $executor>(
                self, client: &'w T, now: CredentialTimestamp, bytes: &'w mut [u8],
                mut response: ResponseBuffer<'b>,
            ) -> impl Future<Output = Result<CheckedResponseGuard<'b>, UploadFailure<T::Error>>> $(+ $send)? + 'w
            where 'a: 'w {
                let mut scratch = scratch(bytes);
                async move {
                    execute!(self, client, now, PreparedBody, scratch, |wire, body| {
                        let mut body = body;
                        let result = client.$send_upload(wire, self.request.raw_response_policy(), &mut body,
                            scratch.as_mut_slice(), response.writer()).await;
                        checked(self.request, response, result)
                    })
                }
            }

            /// One transactional asynchronous download. Aborts the sink on
            /// cancellation, including when the returned future is never polled.
            pub fn $download<'w, T: $executor, D: $sink $(+ $send)?>(
                self, client: &'w T, now: CredentialTimestamp, sink: &'w mut D, bytes: &'w mut [u8],
                outcome: &'w mut StreamOutcome,
            ) -> impl Future<Output = Result<StreamCompletion, DownloadFailure<T::Error, D::Error>>> $(+ $send)? + 'w
            where 'a: 'w {
                let mut scratch = scratch(bytes);
                let mut sink = PendingSink::new(sink, D::$abort, outcome);
                async move {
                    execute!(self, client, now, Download, scratch, |wire, _body| {
                        client.$send_download(wire, sink.handoff(), scratch.as_mut_slice(), outcome)
                            .await.map_err(|error| error.map(TransferFailure::Execution))
                    })
                }
            }
        }
    };
}

asynchronous!(
    AsyncTransferExecutor,
    AsyncStreamSource,
    AsyncStreamSink,
    abort,
    upload_async,
    upload_body_async,
    download_async,
    upload_prepared,
    download_prepared,
    Send
);
asynchronous!(
    LocalTransferExecutor,
    LocalAsyncStreamSource,
    LocalAsyncStreamSink,
    abort_local,
    upload_local,
    upload_body_local,
    download_local,
    upload_prepared_local,
    download_prepared_local
);
