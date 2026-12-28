//! Bound the producer, not just the executor's response. A successful response
//! before the terminal signed frame and EOF must never create a part receipt.
use cloud_sdk::transport::{
    AsyncStreamSink, AsyncStreamSource, AsyncTransferExecutor, BlockingStreamSink,
    BlockingStreamSource, BlockingTransferExecutor, BoundTransport, DownloadFailure,
    EndpointIdentity, EndpointIdentityError, LocalAsyncStreamSink, LocalAsyncStreamSource,
    LocalTransferExecutor, PreparedTransfer, RawResponsePolicy, ResponseWriter, StreamCompletion,
    StreamExecutionError, StreamFraming, StreamOutcome, StreamRead, StreamReplayability,
    TransportFailure,
};

pub(super) struct Complete<'a, E>(pub &'a E);

impl<E: BoundTransport> BoundTransport for Complete<'_, E> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.0.endpoint_identity()
    }
}

struct Source<'a, S, const LOCAL: bool> {
    inner: &'a mut S,
    left: u64,
    eof: bool,
    failed: bool,
}

impl<'a, S, const L: bool> Source<'a, S, L> {
    fn new(inner: &'a mut S, call: &PreparedTransfer<'_>) -> Result<Self, TransportFailure<()>> {
        let StreamFraming::Declared(left) = call.policy().framing() else {
            return Err(TransportFailure::not_sent(()));
        };
        Ok(Self {
            inner,
            left,
            eof: false,
            failed: false,
        })
    }

    fn observe<E>(
        &mut self,
        step: Result<StreamRead, E>,
        capacity: usize,
    ) -> Result<StreamRead, ()> {
        if self.failed || self.eof {
            self.failed = true;
            return Err(());
        }
        self.failed = true;
        let step = step.map_err(|_| ())?;
        match step {
            StreamRead::End if self.left == 0 => self.eof = true,
            StreamRead::Chunk(n) if n > 0 && n <= capacity => {
                self.left = self
                    .left
                    .checked_sub(u64::try_from(n).map_err(|_| ())?)
                    .ok_or(())?;
            }
            _ => return Err(()),
        }
        self.failed = false;
        Ok(step)
    }

    fn finish(self) -> Result<(), TransportFailure<()>> {
        if self.eof && !self.failed {
            Ok(())
        } else {
            Err(TransportFailure::possibly_sent(()))
        }
    }
}

impl<S: BlockingStreamSource> BlockingStreamSource for Source<'_, S, false> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead, ()> {
        let step = self.inner.read_chunk(out);
        self.observe(step, out.len())
    }
}

impl<S: AsyncStreamSource + Send> AsyncStreamSource for Source<'_, S, false> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'b>(&'b mut self, out: &'b mut [u8]) -> Result<StreamRead, ()> {
        let step = self.inner.read_chunk(out).await;
        self.observe(step, out.len())
    }
}

impl<S: LocalAsyncStreamSource> LocalAsyncStreamSource for Source<'_, S, true> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk_local<'b>(&'b mut self, out: &'b mut [u8]) -> Result<StreamRead, ()> {
        let step = self.inner.read_chunk_local(out).await;
        self.observe(step, out.len())
    }
}

fn redact<H, D>(error: DownloadFailure<H, D>) -> DownloadFailure<(), D> {
    use StreamExecutionError::{EmptyScratch, InvalidSourceLength, Progress, Sink, Source};
    error.map(|e| match e {
        EmptyScratch => EmptyScratch,
        InvalidSourceLength => InvalidSourceLength,
        Progress(p) => Progress(p),
        Source(_) => Source(()),
        Sink(d) => Sink(d),
    })
}

impl<E: BlockingTransferExecutor> BlockingTransferExecutor for Complete<'_, E> {
    type Error = ();
    fn upload_prepared<S: BlockingStreamSource>(
        &self,
        call: PreparedTransfer<'_>,
        policy: RawResponsePolicy<'_>,
        source: &mut S,
        scratch: &mut [u8],
        writer: &mut ResponseWriter<'_>,
    ) -> Result<(), TransportFailure<()>> {
        let mut tracked = Source::<_, false>::new(source, &call)?;
        self.0
            .upload_prepared(call, policy, &mut tracked, scratch, writer)
            .map_err(|e| e.map(|_| ()))?;
        tracked.finish()
    }

    fn download_prepared<D: BlockingStreamSink>(
        &self,
        call: PreparedTransfer<'_>,
        sink: &mut D,
        scratch: &mut [u8],
        outcome: &mut StreamOutcome,
    ) -> Result<StreamCompletion, DownloadFailure<(), D::Error>> {
        self.0
            .download_prepared(call, sink, scratch, outcome)
            .map_err(redact)
    }
}

macro_rules! asynchronous {
    ($executor:ident,$upload:ident,$source:ident,$download:ident,$sink:ident,$local:literal $(,$send:ident)?)=>{
        impl<E:$executor> $executor for Complete<'_,E>{
            type Error=();
            async fn $upload<'a,'b:'a,S:$source $(+$send)? +'a>(
                &'a self,call:PreparedTransfer<'a>,policy:RawResponsePolicy<'a>,source:&'a mut S,
                scratch:&'a mut [u8],writer:&'a mut ResponseWriter<'b>,
            )->Result<(),TransportFailure<()>>{
                let mut tracked=Source::<_,$local>::new(source,&call)?;
                self.0.$upload(call,policy,&mut tracked,scratch,writer).await.map_err(|e|e.map(|_|()))?;
                tracked.finish()
            }

            async fn $download<'a,D:$sink $(+$send)? +'a>(
                &'a self,call:PreparedTransfer<'a>,sink:&'a mut D,scratch:&'a mut [u8],outcome:&'a mut StreamOutcome,
            )->Result<StreamCompletion,DownloadFailure<(),D::Error>>{
                self.0.$download(call,sink,scratch,outcome).await.map_err(redact)
            }
        }
    };
}

asynchronous!(
    AsyncTransferExecutor,
    upload_prepared,
    AsyncStreamSource,
    download_prepared,
    AsyncStreamSink,
    false,
    Send
);
asynchronous!(
    LocalTransferExecutor,
    upload_prepared_local,
    LocalAsyncStreamSource,
    download_prepared_local,
    LocalAsyncStreamSink,
    true
);
