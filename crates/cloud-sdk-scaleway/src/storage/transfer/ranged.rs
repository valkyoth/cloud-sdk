use super::*;
use crate::storage::{
    Access, Budget, Intent, Scratch, Storage,
    object::{Condition, ETag, Object, Range, Read},
};
use cloud_sdk::transport::{
    AsyncAuthorizedRawHttpExecutor, AsyncStreamSink, BlockingAuthorizedRawHttpExecutor,
    BlockingStreamSink, DeliveryClassified, LocalAsyncStreamSink, LocalAuthorizedRawHttpExecutor,
    StreamAttempt, StreamCompletion, StreamOutcome, StreamPartialState,
};
use cloud_sdk_sanitization::SecretBuffer;
use sha2::{Digest, Sha256};

/// One atomic download built from independently approved, exact, bounded
/// ranges. The sink must hide tentative bytes until commit and roll back
/// synchronously on abort. No speculative next range or implicit retry.
#[derive(Clone, Copy)]
pub struct RangedDownload<'a> {
    /// Independently configured bucket.
    pub client: Storage<'a>,
    /// Exact key and optional version.
    pub object: Object<'a>,
    /// Strong validator sent on every request.
    pub etag: ETag<'a>,
    /// Expected positive complete length.
    pub length: u64,
    /// Full-object SHA-256 supplied independently of the object service.
    pub expected: &'a Checksum,
    /// Maximum bytes per response, at most 16 MiB.
    pub chunk: usize,
    /// Acceptable media types, empty for application/octet-stream.
    pub media: &'a [&'a str],
}

struct Buffers<'a>(SecretBuffer<'a>, SecretBuffer<'a>);

impl<'a> From<Scratch<'a>> for Buffers<'a> {
    fn from(s: Scratch<'a>) -> Self {
        Self(SecretBuffer::new(s.body), SecretBuffer::new(s.headers))
    }
}

struct Pending<'a, S> {
    sink: &'a mut S,
    abort: fn(&mut S, StreamPartialState),
    dirty: bool,
}

impl<S> Drop for Pending<'_, S> {
    fn drop(&mut self) {
        if self.dirty {
            (self.abort)(self.sink, StreamPartialState::RollbackRequired);
        }
    }
}

impl RangedDownload<'_> {
    fn validate(&self, buffers: &Buffers<'_>) -> Result<StreamPolicy> {
        if self.length == 0
            || self.length > 5_000_000_000_000
            || self.chunk == 0
            || self.chunk > MAX_STREAM_CHUNK_BYTES
            || self.chunk.max(super::super::ERROR_LIMIT) > buffers.0.as_slice().len()
            || buffers.1.as_slice().len() < cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES
        {
            return Err(Error::Limit);
        }
        let max_parts = u64::from(MAX_STREAM_CHUNKS);
        if u64::try_from(self.chunk)
            .map_err(|_| Error::Limit)?
            .saturating_mul(max_parts)
            < self.length
        {
            return Err(Error::Limit);
        }
        policy(self.length, StreamKind::FiniteDownload, self.chunk)
    }
}

macro_rules! download {
    ($this:ident,$exec:ident,$cred:ident,$approve:ident,$buffers:ident,$sink:ident,
        $execute:ident,$write:ident,$commit:ident,$abort:ident $(,$await:ident)?)=>{{
        let mut buffers=$buffers;
        let policy=$this.validate(&buffers)?;
        let mut state=StreamOutcome::new();
        let mut progress=StreamAttempt::new(policy,&mut state);
        let mut pending=Pending{sink:$sink,abort:|s,p|s.$abort(p),dirty:false};
        let mut hash=Sha256::new();
        let limit=u64::try_from($this.chunk).map_err(|_|Error::Limit)?;
        while progress.progress().bytes()<$this.length {
            progress.begin_source_observation().map_err(|_|Error::Limit)?;
            let first=progress.progress().bytes();
            let last=first.saturating_add(limit).min($this.length).saturating_sub(1);
            let range=Range{first,last};
            let read=Read {
                range:Some(range),condition:Some(Condition::Match($this.etag)),
                total:Some($this.length),media:$this.media,..Read::default()
            };
            let request=$this.client.get_object($this.object,read,$this.chunk)?;
            let budget=$approve(range)?;
            let access=Access::Signed($cred);
            let scratch=Scratch{body:buffers.0.as_mut_slice(),headers:buffers.1.as_mut_slice()};
            let reply=request.approve(Action::GetObject, Intent::Read,budget)?
                .$execute($exec,access,scratch)$(.$await)??;
            let mut chunk=reply.value.bytes();
            progress.begin_chunk(chunk.len()).map_err(|_|Error::Integrity)?;
            hash.update(chunk);
            while !chunk.is_empty() {
                progress.begin_sink_observation().map_err(|_|Error::Limit)?;
                pending.dirty=true;
                let n=pending.sink.$write(chunk)$(.$await)?.map_err(|_|Error::Integrity)?;
                progress.advance(n).map_err(|_|Error::Integrity)?;
                chunk=chunk.get(n..).ok_or(Error::Integrity)?;
            }
        }
        progress.begin_source_observation().map_err(|_|Error::Limit)?;
        let complete=progress.finish().map_err(|_|Error::Integrity)?;
        if &Checksum::finish(hash)!=$this.expected {return Err(Error::Integrity);}
        pending.sink.$commit()$(.$await)?.map_err(|_|Error::Integrity)?;
        pending.dirty=false;
        progress.commit_sink().map_err(|_|Error::Integrity)?;
        Ok(complete)
    }};
}

impl RangedDownload<'_> {
    /// Invoke authorize once per range before dispatch. No data becomes
    /// visible until all responses and the independent final checksum pass.
    pub fn download_blocking(
        self,
        executor: &(impl BlockingAuthorizedRawHttpExecutor<Error: DeliveryClassified> + ?Sized),
        credential: SigningSnapshot<'_>,
        mut authorize: impl FnMut(Range) -> Result<Budget>,
        sink: &mut impl BlockingStreamSink,
        scratch: Scratch<'_>,
    ) -> Result<StreamCompletion> {
        let buffers = Buffers::from(scratch);
        download!(
            self,
            executor,
            credential,
            authorize,
            buffers,
            sink,
            execute_blocking,
            write_chunk,
            commit,
            abort
        )
    }

    /// Send-async bounded range download with cancellation rollback.
    pub fn download_async(
        self,
        executor: &(impl AsyncAuthorizedRawHttpExecutor<Error: DeliveryClassified> + Sync + ?Sized),
        credential: SigningSnapshot<'_>,
        mut authorize: impl FnMut(Range) -> Result<Budget> + Send,
        sink: &mut (impl AsyncStreamSink + Send),
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<StreamCompletion>> + Send {
        let buffers = Buffers::from(scratch);
        async move {
            download!(
                self,
                executor,
                credential,
                authorize,
                buffers,
                sink,
                execute_async,
                write_chunk,
                commit,
                abort,
                await
            )
        }
    }

    /// Local-async equivalent for single-threaded transports and sinks.
    pub fn download_local_async(
        self,
        executor: &(impl LocalAuthorizedRawHttpExecutor<Error: DeliveryClassified> + ?Sized),
        credential: SigningSnapshot<'_>,
        mut authorize: impl FnMut(Range) -> Result<Budget>,
        sink: &mut impl LocalAsyncStreamSink,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<StreamCompletion>> {
        let buffers = Buffers::from(scratch);
        async move {
            download!(
                self,
                executor,
                credential,
                authorize,
                buffers,
                sink,
                execute_local_async,
                write_chunk_local,
                commit_local,
                abort_local,
                await
            )
        }
    }
}
