use super::{
    BlockingStreamingResponse, RawBlockingClient, RawHttpError, RawTransportFailure, RawUpload,
};
use crate::shared::download;
use cloud_sdk::transport::{
    BlockingStreamSink, BlockingStreamSource, BlockingTransferExecutor, DownloadFailure,
    PreparedTransfer, RawResponsePolicy, ResponseWriter, StreamCompletion, StreamOutcome,
    drive_blocking_stream,
};

impl BlockingTransferExecutor for RawBlockingClient {
    type Error = RawHttpError;

    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        transfer: PreparedTransfer<'_>,
        response_policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), RawTransportFailure> {
        let (request, upload) = RawUpload::prepared(transfer, source, scratch);
        self.execute_upload(request, response_policy, upload, response)
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        let mut transaction = download::Transaction::<_, false>::new(sink, D::abort);
        let mut scratch = download::scratch(scratch, outcome);
        download::check_scratch(&scratch)?;
        let policy = transfer.policy();
        let runtime = super::runtime::Runtime::new().map_err(download::open_error)?;
        let response = runtime
            .block_on(self.inner.open_prepared(transfer))
            .map_err(download::open_error)?
            .map_err(download::open_error)?;
        transaction.deadline = Some(response.deadline());
        let mut source = BlockingStreamingResponse { response, runtime };
        drive_blocking_stream(
            policy,
            &mut source,
            &mut transaction,
            scratch.as_mut_slice(),
            outcome,
        )
        .map_err(download::stream_error)
    }
}
