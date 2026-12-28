use core::future::Future;

use super::PreparedTransfer;
use crate::transport::{
    AsyncStreamSink, AsyncStreamSource, BlockingStreamSink, BlockingStreamSource, BoundTransport,
    LocalAsyncStreamSink, LocalAsyncStreamSource, RawResponsePolicy, ResponseWriter,
    StreamCompletion, StreamExecutionError, StreamOutcome, TransportFailure,
};

/// A delivery-classified download failure retaining the transport or sink
/// cause without including its payload in diagnostics.
pub type DownloadFailure<H, D> = TransportFailure<StreamExecutionError<H, D>>;

/// Trusted executor for exactly one prepared transfer. Verify the actual HTTPS
/// endpoint before copying credentials, polling a source or starting I/O.
/// Preserve all supplied values. No redirects, retries or implicit credentials.
///
/// Uploads stage a bounded response only after source completion. Downloads
/// commit the caller's transactional sink only after a complete identity-coded
/// HTTP 200 response, validated framing and policy accounting. On failure,
/// clear scratch, abort tentative output and preserve delivery classification.
pub trait BlockingTransferExecutor: BoundTransport {
    /// Payload-free HTTP error before delivery classification.
    type Error;

    /// Sends one finite upload. A remote partial write is not reversible.
    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        transfer: PreparedTransfer<'_>,
        response_policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), TransportFailure<Self::Error>>;

    /// Drives one transactional download, including exactly one sink commit
    /// on success or one synchronous abort on failure.
    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>>;
}

/// Send-async counterpart to [`BlockingTransferExecutor`]. Arm scratch and
/// response/sink cleanup before returning, even if the future is never polled.
pub trait AsyncTransferExecutor: BoundTransport + Sync {
    /// Payload-free HTTP error before delivery classification.
    type Error;

    /// Executes one finite upload without a blocking bridge.
    fn upload_prepared<'a, 'b: 'a, S: AsyncStreamSource + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        response_policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> impl Future<Output = Result<(), TransportFailure<Self::Error>>> + Send + 'a;

    /// Executes one transactional download; cancellation aborts the sink.
    fn download_prepared<'a, D: AsyncStreamSink + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>>> + Send + 'a;
}

/// Local-async counterpart to [`AsyncTransferExecutor`] for sources and sinks
/// that are not Send. All binding, cancellation and cleanup rules still apply.
pub trait LocalTransferExecutor: BoundTransport {
    /// Payload-free HTTP error before delivery classification.
    type Error;

    /// Executes one local finite upload without implicit replay.
    fn upload_prepared_local<'a, 'b: 'a, S: LocalAsyncStreamSource + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        response_policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> impl Future<Output = Result<(), TransportFailure<Self::Error>>> + 'a;

    /// Executes one transactional download; cancellation aborts the sink.
    fn download_prepared_local<'a, D: LocalAsyncStreamSink + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> impl Future<Output = Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>>> + 'a;
}
