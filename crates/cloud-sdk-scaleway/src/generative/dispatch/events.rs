use super::*;
use crate::{
    generative::{Event, StreamProgress, StreamStatus},
    wire::sse,
};
use cloud_sdk::transport::{
    AsyncStreamSource, AuthorizedEventExchange, BlockingStreamSource, LocalAsyncStreamSource,
    StreamReplayability,
};

mod reader;
pub use reader::Events;
use reader::Input;

/// Response scratch for the handshake and independent C11 streaming storage.
/// Construct before reserving an attempt. An abandoned open clears all slices.
pub struct StreamBuffers<'io, 'head> {
    response: Buffers<'head>,
    input: Input<'io>,
}

impl<'io, 'head> StreamBuffers<'io, 'head> {
    /// The error body needs `min(4096, Limits::response)` bytes. The event
    /// decoder needs `framing.scratch_bytes()?` bytes and a nonempty read
    /// buffer. The aggregate cap must not exceed the reviewed response limit.
    pub fn new(
        response: Buffers<'head>,
        framing: sse::Limits,
        decoder: &'io mut [u8],
        chunk: &'io mut [u8],
    ) -> Result<Self, Error> {
        Ok(Self {
            response,
            input: Input::new(framing, decoder, chunk)?,
        })
    }
}

// The handshake goes through the same quota/credential/permit path as JSON.
// Publish the source only after the actual retained response has been checked.
macro_rules! open{
    ($call:ident,$exchange:ident,$snapshot:ident,$clock:ident,$gate:ident,$buffers:ident,$local:literal,$execute:ident,$source:ident $(,$await:ident)?)=>{{
        let StreamBuffers{response,input}=$buffers;
        let spec=input.prepare($call.context);
        let preflight=spec.as_ref().map(|_|()).map_err(|e|*e);
        let client=&$exchange;
        run!(@checked preflight,|_,_|Ok(()),$call,client,$snapshot,$clock,$gate,response,$local,$execute $(,$await)?)?;
        let reject=|e|Failure::response_started_with_status(StatusCode::OK,e);
        let source=$exchange.into_source().ok_or_else(||reject(Error::Transport))?;
        if $source::replayability(&source)!=StreamReplayability::NotReplayable{return Err(reject(Error::Binding));}
        Ok(Events::new(input,spec.map_err(reject)?,source))
    }};
}

impl<'p, 'a> Call<'p, 'a> {
    /// Open an authorized POST, checking the HTTP head before returning
    /// the first pull opportunity. HTTP success does not imply SSE completion.
    pub fn open_blocking<'io, T>(
        self,
        exchange: T,
        snapshot: &CredentialSnapshot<'_, BearerToken>,
        clock: &impl Clock,
        gate: &mut RateGate<'_>,
        buffers: StreamBuffers<'io, '_>,
    ) -> Result<Events<'io, T::Source>, Failure>
    where
        T: BlockingAuthorizedRawHttpExecutor + AuthorizedEventExchange,
        T::Error: DeliveryClassified,
        T::Source: BlockingStreamSource,
    {
        open!(
            self,
            exchange,
            snapshot,
            clock,
            gate,
            buffers,
            false,
            execute_blocking_observed,
            BlockingStreamSource
        )
    }

    /// Open once with a Send exchange. Dropping the future consumes the permit.
    pub async fn open_async<'w, 'io, T>(
        self,
        exchange: T,
        snapshot: &'w CredentialSnapshot<'_, BearerToken>,
        clock: &'w (impl Clock + Sync),
        gate: &'w mut RateGate<'_>,
        buffers: StreamBuffers<'io, 'w>,
    ) -> Result<Events<'io, T::Source>, Failure>
    where
        T: AsyncAuthorizedRawHttpExecutor + AuthorizedEventExchange + Sync + Send,
        T::Error: DeliveryClassified,
        T::Source: AsyncStreamSource + Send,
        'p: 'w,
        'a: 'w,
    {
        open!(
            self,
            exchange,
            snapshot,
            clock,
            gate,
            buffers,
            false,
            execute_async_observed,
            AsyncStreamSource,
            await
        )
    }

    /// Open with an executor or source that need not be Send.
    pub async fn open_local<'w, 'io, T>(
        self,
        exchange: T,
        snapshot: &'w CredentialSnapshot<'_, BearerToken>,
        clock: &'w impl Clock,
        gate: &'w mut RateGate<'_>,
        buffers: StreamBuffers<'io, 'w>,
    ) -> Result<Events<'io, T::Source>, Failure>
    where
        T: LocalAuthorizedRawHttpExecutor + AuthorizedEventExchange,
        T::Error: DeliveryClassified,
        T::Source: LocalAsyncStreamSource,
        'p: 'w,
        'a: 'w,
    {
        open!(
            self,
            exchange,
            snapshot,
            clock,
            gate,
            buffers,
            true,
            execute_local_async_observed,
            LocalAsyncStreamSource,
            await
        )
    }
}
