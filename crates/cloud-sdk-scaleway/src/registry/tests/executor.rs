use super::stream::Source;
use super::*;

impl Fixture<'_> {
    pub(super) fn check_field(&self, expected: EndpointIdentity<'_>, field: HeaderValue<'_>) {
        assert_eq!(expected, self.destination.identity());
        assert!(matches!(
            field.as_str(),
            "Bearer fixture" | "Basic bm9sb2dpbjpmaXh0dXJl"
        ));
    }

    fn check_transfer(&self, transfer: &PreparedTransfer<'_>) {
        self.transfers.fetch_add(1, Ordering::Relaxed);
        let TransferAuthorization::Authorization(value) = transfer.authorization() else {
            unreachable!("unexpected credential field")
        };
        self.check_field(transfer.expected(), value);
        let request = transfer.request();
        assert!(request.body().is_empty());
        assert!(request.headers().get("authorization").is_none());
        if request.method() == Method::Get {
            assert_eq!(
                request.target().as_str(),
                format!("/v2/team/app/blobs/{SHA}")
            );
            assert_eq!(transfer.policy().sink_mode(), StreamSinkMode::Transactional);
        } else {
            assert_eq!(transfer.policy().sink_mode(), StreamSinkMode::Direct);
        }
    }
}

#[derive(Default)]
struct Collect(alloc::vec::Vec<u8>);

impl BlockingStreamSink for Collect {
    type Error = ();

    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, ()> {
        self.0.extend_from_slice(input);
        Ok(input.len())
    }

    fn commit(&mut self) -> Result<(), ()> {
        Ok(())
    }

    fn abort(&mut self, _: StreamPartialState) {
        self.0.clear();
    }
}

impl AsyncStreamSink for Collect {
    type Error = ();
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ()> {
        BlockingStreamSink::write_chunk(self, input)
    }
    async fn commit(&mut self) -> Result<(), ()> {
        Ok(())
    }
    fn abort(&mut self, _: StreamPartialState) {
        self.0.clear();
    }
}

impl BlockingTransferExecutor for Fixture<'_> {
    type Error = ();

    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        transfer: PreparedTransfer<'_>,
        policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), TransportFailure<Self::Error>> {
        self.check_transfer(&transfer);
        let mut bytes = Collect::default();
        let mut outcome = StreamOutcome::new();
        drive_blocking_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
            .map_err(|_| TransportFailure::possibly_sent(()))?;
        BlockingRawHttpExecutor::execute(
            self,
            transfer.request().with_body(&bytes.0),
            policy,
            response,
        )
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        self.check_transfer(&transfer);
        let mut source = Source(Some(b"abc"));
        drive_blocking_stream(transfer.policy(), &mut source, sink, scratch, outcome)
            .map_err(TransportFailure::response_started)
    }
}

impl AsyncTransferExecutor for Fixture<'_> {
    type Error = ();

    async fn upload_prepared<'a, 'b: 'a, S: AsyncStreamSource + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> Result<(), TransportFailure<Self::Error>> {
        self.check_transfer(&transfer);
        let mut bytes = Collect::default();
        let mut outcome = StreamOutcome::new();
        drive_async_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
            .await
            .map_err(|_| TransportFailure::possibly_sent(()))?;
        BlockingRawHttpExecutor::execute(
            self,
            transfer.request().with_body(&bytes.0),
            policy,
            response,
        )
    }

    async fn download_prepared<'a, D: AsyncStreamSink + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        self.check_transfer(&transfer);
        if self.wait_before_download {
            core::future::pending::<()>().await;
        }
        let mut source = Source(Some(b"abc"));
        drive_async_stream(transfer.policy(), &mut source, sink, scratch, outcome)
            .await
            .map_err(TransportFailure::response_started)
    }
}

impl LocalTransferExecutor for Fixture<'_> {
    type Error = ();

    async fn upload_prepared_local<'a, 'b: 'a, S: LocalAsyncStreamSource + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        policy: RawResponsePolicy<'a>,
        source: &'a mut S,
        scratch: &'a mut [u8],
        response: &'a mut ResponseWriter<'b>,
    ) -> Result<(), TransportFailure<Self::Error>> {
        self.check_transfer(&transfer);
        let mut bytes = Collect::default();
        let mut outcome = StreamOutcome::new();
        drive_local_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
            .await
            .map_err(|_| TransportFailure::possibly_sent(()))?;
        BlockingRawHttpExecutor::execute(
            self,
            transfer.request().with_body(&bytes.0),
            policy,
            response,
        )
    }

    async fn download_prepared_local<'a, D: LocalAsyncStreamSink + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        self.check_transfer(&transfer);
        if self.wait_before_download {
            core::future::pending::<()>().await;
        }
        let mut source = Source(Some(b"abc"));
        drive_local_stream(transfer.policy(), &mut source, sink, scratch, outcome)
            .await
            .map_err(TransportFailure::response_started)
    }
}
