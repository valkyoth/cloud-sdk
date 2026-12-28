use super::*;
use cloud_sdk::transport::{MAX_STREAM_CHUNK_BYTES, StreamRead};
use core::fmt;

pub(super) struct Input<'a> {
    framing: sse::Limits,
    decoder: sse::Decoder<'a>,
    chunk: SecretBuffer<'a>,
    start: usize,
    end: usize,
    waits: u8,
    callbacks: u8,
}

impl<'a> Input<'a> {
    pub(super) fn new(
        framing: sse::Limits,
        scratch: &'a mut [u8],
        chunk: &'a mut [u8],
    ) -> Result<Self, Error> {
        sanitize_bytes(scratch);
        sanitize_bytes(chunk);
        if framing.max_line_bytes == 0
            || framing.max_line_bytes > framing.max_event_bytes
            || framing.max_event_bytes > framing.max_stream_bytes
            || framing.max_events < 2
            || chunk.is_empty()
            || chunk.len() > MAX_STREAM_CHUNK_BYTES
        {
            return Err(Error::Limit);
        }
        let decoder = sse::Decoder::new(scratch, framing)?;
        Ok(Self {
            framing,
            decoder,
            chunk: SecretBuffer::new(chunk),
            start: 0,
            end: 0,
            waits: 0,
            callbacks: 0,
        })
    }

    pub(super) fn prepare(&self, context: Context<'_>) -> Result<reply::Protocol, Error> {
        if self.framing.max_stream_bytes > context.limits.response {
            return Err(Error::Limit);
        }
        reply::Protocol::new(context.request)
    }

    fn drain(
        &mut self,
        protocol: &mut reply::Protocol,
        progress: &mut StreamProgress,
    ) -> Result<Option<Event>, Error> {
        while self.start < self.end {
            let mut remaining = self
                .chunk
                .as_slice()
                .get(self.start..self.end)
                .ok_or(Error::Limit)?;
            let frame = self.decoder.next_event(&mut remaining)?;
            self.start = self.end.checked_sub(remaining.len()).ok_or(Error::Limit)?;
            let mut observed = *progress;
            if let Some(frame) = frame
                && let Some(event) =
                    protocol.decode(frame, self.framing.max_event_bytes, &mut observed)?
            {
                observed.events = observed.events.checked_add(1).ok_or(Error::Limit)?;
                *progress = observed;
                return Ok(Some(event));
            }
        }
        sanitize_bytes(
            self.chunk
                .as_mut_slice()
                .get_mut(..self.end)
                .ok_or(Error::Limit)?,
        );
        self.start = 0;
        self.end = 0;
        Ok(None)
    }

    // Match the neutral driver's cooperative budget for immediately-ready reads.
    async fn cooperate(&mut self) {
        self.callbacks = self.callbacks.saturating_add(1);
        if self.callbacks == 64 {
            self.callbacks = 0;
            let mut yielded = false;
            core::future::poll_fn(|cx| {
                if yielded {
                    return core::task::Poll::Ready(());
                }
                yielded = true;
                cx.waker().wake_by_ref();
                core::task::Poll::Pending
            })
            .await;
        }
    }

    fn accept(
        &mut self,
        read: StreamRead,
        protocol: &reply::Protocol,
        progress: &mut StreamProgress,
    ) -> Result<bool, Error> {
        match read {
            StreamRead::End => {
                self.decoder.finish().map_err(|error| match error {
                    crate::wire::CodecError::Truncated => Error::Incomplete,
                    _ => error.into(),
                })?;
                if !protocol.ended() {
                    return Err(Error::Incomplete);
                }
                progress.status = StreamStatus::Complete;
                return Ok(true);
            }
            StreamRead::Wait => {
                self.waits = self
                    .waits
                    .checked_add(1)
                    .filter(|n| *n <= 16)
                    .ok_or(Error::Limit)?;
            }
            StreamRead::Chunk(n) => {
                if n == 0 || n > self.chunk.as_slice().len() {
                    return Err(Error::Transport);
                }
                progress.bytes = progress
                    .bytes
                    .checked_add(n)
                    .filter(|total| *total <= self.framing.max_stream_bytes)
                    .ok_or(Error::Limit)?;
                self.waits = 0;
                self.start = 0;
                self.end = n;
            }
        }
        Ok(false)
    }
}

struct Reader<'a, S> {
    input: Input<'a>,
    protocol: reply::Protocol,
    source: S,
}

/// A pull-based event sequence. Every item is provisional until the caller
/// drains through `Ok(None)` and checks progress. No background polling,
/// automatic retry, implicit reconnection or tool invocation.
#[must_use]
pub struct Events<'a, S> {
    reader: Option<Reader<'a, S>>,
    progress: StreamProgress,
}

impl<S> fmt::Debug for Events<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Events([redacted])")
    }
}

impl<'a, S> Events<'a, S> {
    pub(super) fn new(input: Input<'a>, protocol: reply::Protocol, source: S) -> Self {
        Self {
            reader: Some(Reader {
                input,
                protocol,
                source,
            }),
            progress: StreamProgress::new(),
        }
    }

    /// Retain accepted usage and byte counts even after an interrupted read.
    #[must_use]
    pub const fn progress(&self) -> StreamProgress {
        self.progress
    }

    /// Close immediately, clearing the decoder and read scratch. This does
    /// not revoke the remote request, reverse billing or rearm the permit.
    pub fn cancel(mut self) -> StreamProgress {
        if self.reader.take().is_some() {
            self.progress.status = StreamStatus::Interrupted;
        }
        self.progress
    }
}

// Taking the entire reader before the await ensures cancelling any polled
// read closes the source and clears the buffered remainder exactly once.
macro_rules! pull{
    ($this:ident,$method:ident $(,$await:ident)?)=>{{
        if $this.progress.status==StreamStatus::Complete{return Ok(None);}
        let mut reader=$this.reader.take().ok_or(Error::Closed)?;
        $this.progress.status=StreamStatus::Interrupted;
        loop{
            if let Some(event)=reader.input.drain(&mut reader.protocol,&mut $this.progress)?{
                $this.reader=Some(reader);
                $this.progress.status=StreamStatus::Receiving;
                return Ok(Some(event));
            }
            let read=reader.source.$method(reader.input.chunk.as_mut_slice())$(.$await)?.map_err(|_|Error::Transport)?;
            if reader.input.accept(read,&reader.protocol,&mut $this.progress)?{return Ok(None);}
            $(reader.input.cooperate().$await;)?
        }
    }};
}

impl<S: BlockingStreamSource> Events<'_, S> {
    /// Read at most one data event. Only a checked terminal marker followed
    /// by clean EOF returns `Ok(None)`.
    pub fn next_blocking(&mut self) -> Result<Option<Event>, Error> {
        pull!(self, read_chunk)
    }
}
impl<S: AsyncStreamSource + Send> Events<'_, S> {
    /// Await one event. Cancelling a polled read is terminal for this source.
    pub async fn next_async(&mut self) -> Result<Option<Event>, Error> {
        pull!(self, read_chunk, await)
    }
}
impl<S: LocalAsyncStreamSource> Events<'_, S> {
    /// Local-only equivalent of `next_async`.
    pub async fn next_local(&mut self) -> Result<Option<Event>, Error> {
        pull!(self, read_chunk_local, await)
    }
}
