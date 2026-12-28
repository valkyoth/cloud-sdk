use super::*;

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
        self.check(&transfer, policy);
        let mut bytes = Collect::default();
        if !self.skip {
            let mut outcome = StreamOutcome::new();
            drive_blocking_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
                .map_err(|_| TransportFailure::possibly_sent(()))?;
        }
        self.respond(transfer, &bytes.0, response)
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        transfer: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        let _ = (transfer, sink, scratch, outcome);
        unreachable!()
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
        self.check(&transfer, policy);
        let mut bytes = Collect::default();
        if !self.skip {
            if self.pending {
                core::future::pending::<()>().await;
            }
            let mut outcome = StreamOutcome::new();
            drive_async_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
                .await
                .map_err(|_| TransportFailure::possibly_sent(()))?;
        }
        self.respond(transfer, &bytes.0, response)
    }

    async fn download_prepared<'a, D: AsyncStreamSink + Send + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        let _ = (transfer, sink, scratch, outcome);
        unreachable!()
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
        self.check(&transfer, policy);
        let mut bytes = Collect::default();
        if !self.skip {
            if self.pending {
                core::future::pending::<()>().await;
            }
            let mut outcome = StreamOutcome::new();
            drive_local_stream(transfer.policy(), source, &mut bytes, scratch, &mut outcome)
                .await
                .map_err(|_| TransportFailure::possibly_sent(()))?;
        }
        self.respond(transfer, &bytes.0, response)
    }

    async fn download_prepared_local<'a, D: LocalAsyncStreamSink + 'a>(
        &'a self,
        transfer: PreparedTransfer<'a>,
        sink: &'a mut D,
        scratch: &'a mut [u8],
        outcome: &'a mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<Self::Error, D::Error>> {
        let _ = (transfer, sink, scratch, outcome);
        unreachable!()
    }
}
