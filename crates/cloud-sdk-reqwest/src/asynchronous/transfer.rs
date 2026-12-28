use super::{RawAsyncClient, RawHttpError, RawTransportFailure, RawUpload};
use crate::shared::download;
use cloud_sdk::transport::{
    AsyncStreamSink, AsyncStreamSource, AsyncTransferExecutor, DownloadFailure,
    LocalAsyncStreamSink, LocalAsyncStreamSource, LocalTransferExecutor, PreparedTransfer,
    RawResponsePolicy, ResponseWriter, StreamCompletion, StreamOutcome, drive_async_stream,
    drive_local_stream,
};
use core::future::Future;

macro_rules! transfer_executor {
    ($contract:ident, $upload:ident, $execute:ident, $source:ident,
     $download:ident, $drive:ident, $sink:ident, $abort:ident, $local:literal $(, $send:ident)?) => {
        impl $contract for RawAsyncClient {
            type Error = RawHttpError;

            fn $upload<'a, 'b: 'a, S: $source $(+ $send)? + 'a>(
                &'a self,
                transfer: PreparedTransfer<'a>,
                response_policy: RawResponsePolicy<'a>,
                source: &'a mut S,
                scratch: &'a mut [u8],
                response: &'a mut ResponseWriter<'b>,
            ) -> impl Future<Output = Result<(), RawTransportFailure>> $(+ $send)? + 'a {
                let (request, upload) = RawUpload::prepared(transfer, source, scratch);
                self.$execute(request, response_policy, upload, response)
            }

            fn $download<'a, D: $sink $(+ $send)? + 'a>(
                &'a self,
                transfer: PreparedTransfer<'a>,
                sink: &'a mut D,
                scratch: &'a mut [u8],
                outcome: &'a mut StreamOutcome,
            ) -> impl Future<Output = Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>>> $(+ $send)? + 'a {
                let mut transaction = download::Transaction::<_, $local>::new(sink, D::$abort);
                let mut scratch = download::scratch(scratch, outcome);
                async move {
                    download::check_scratch(&scratch)?;
                    let policy = transfer.policy();
                    let mut source = self.inner.open_prepared(transfer).await.map_err(download::open_error)?;
                    transaction.deadline = Some(source.deadline());
                    $drive(policy, &mut source, &mut transaction, scratch.as_mut_slice(), outcome)
                        .await.map_err(download::stream_error)
                }
            }
        }
    };
}

transfer_executor!(
    AsyncTransferExecutor,
    upload_prepared,
    execute_upload,
    AsyncStreamSource,
    download_prepared,
    drive_async_stream,
    AsyncStreamSink,
    abort,
    false,
    Send
);
transfer_executor!(
    LocalTransferExecutor,
    upload_prepared_local,
    execute_upload_local,
    LocalAsyncStreamSource,
    download_prepared_local,
    drive_local_stream,
    LocalAsyncStreamSink,
    abort_local,
    true
);
