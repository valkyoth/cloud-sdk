use super::*;
use crate::wire::sse;

mod state;
pub(in crate::generative) use state::Protocol;
pub use state::{StreamProgress, StreamStatus, StreamUsage};

tag!(ChatChunkKind,"Chat stream or complete message discriminator.",
    Chunk=>"chat.completion.chunk",Completion=>"chat.completion");
record!(FunctionDelta,"Untrusted name and argument fragments, not executable JSON.",
    name:Option<Text> =>"name",arguments:Option<Text> =>"arguments");
record!(ToolDelta,"One indexed tool call fragment.",
    index:u8=>"index",id:Option<Text> =>"id",kind:Option<FunctionType> =>"type",
    function:Option<FunctionDelta> =>"function");
record!(AssistantDelta,"Incremental assistant output.",
    role:Option<Assistant> =>"role",content:Option<Text> =>"content",
    reasoning_content:Option<Text> =>"reasoning_content",tool_calls:Option<Vec<ToolDelta>> =>"tool_calls");
record!(ChoiceChunk,"One choice delta or inline message, plus optional termination evidence.",
    index:u8=>"index",delta:Option<AssistantDelta> =>"delta",message:Option<AssistantMessage> =>"message",
    logprobs:Field<Probabilities> =>"logprobs",finish_reason:Option<FinishReason> =>"finish_reason");
record!(ChatChunk,"Incremental chat including the optional final usage-only chunk.",
    id:Text=>"id",object:Option<ChatChunkKind> =>"object",created:Option<u64> =>"created",
    model:Text=>"model",choices:Vec<ChoiceChunk> =>"choices",usage:Option<ChatUsage> =>"usage");

record!(ResponseChunk,"Incremental stateless output. Do not execute tool arguments.",
    id:Text=>"id",object:Option<ResponseType> =>"object",created_at:Option<u64> =>"created_at",
    status:Option<GenerationStatus> =>"status",model:Text=>"model",output:Vec<OutputItem> =>"output",
    text:Option<ResponseText> =>"text",usage:Option<ResponseUsage> =>"usage");

record!(AudioChunk,"A transcription fragment or final transcript with optional token or duration evidence.",
    kind:Text=>"type",delta:Option<Text> =>"delta",text:Option<Text> =>"text",
    logprobs:Option<Vec<TokenProbability>> =>"logprobs",usage:Option<AudioUsage> =>"usage");

/// One typed event. Nothing returned here is a full response on its own.
#[derive(Debug)]
#[non_exhaustive]
pub enum EventData {
    /// A chat message, delta or final accounting record.
    Chat(ChatChunk),
    /// Incremental Responses output.
    Response(ResponseChunk),
    /// Multipart transcription output.
    Audio(AudioChunk),
}

/// A single accepted SSE data frame, never a reconnection instruction.
#[derive(Debug)]
pub struct Event {
    /// Most recent nonempty ID, retained as protected text only.
    pub last_event_id: Option<Text>,
    /// Typed data. Model-generated URLs and tool calls remain inert.
    pub data: EventData,
}

fn remote_error(name: &str) -> bool {
    name.split('.')
        .any(|part| matches!(part, "error" | "failed" | "cancelled" | "incomplete"))
}

impl Protocol {
    pub(in crate::generative) fn decode(
        &mut self,
        frame: sse::Event<'_>,
        limit: usize,
        progress: &mut StreamProgress,
    ) -> Result<Option<Event>, Error> {
        if remote_error(frame.event) {
            return Err(Error::StreamError);
        }
        if self.done {
            return Err(Error::Schema);
        }
        if frame.data == "[DONE]" {
            if frame.event != "message" && frame.event != "done" {
                return Err(Error::Schema);
            }
            self.terminal(progress)?;
            self.done = true;
            return Ok(None);
        }
        let value = json::decode(frame.data.as_bytes(), limit)?;
        if value.get("error")?.is_some_and(|e| e.kind() != Kind::Null) {
            return Err(Error::StreamError);
        }
        for key in ["type", "status"] {
            if let Some(name) = value.get(key)?
                && name.kind() == Kind::Text
                && name.with_text(remote_error)?
            {
                return Err(Error::StreamError);
            }
        }
        let data = self.frame(&value, frame.event, progress)?;
        let last_event_id = (!frame.last_event_id.is_empty())
            .then(|| Text::copy_from(frame.last_event_id))
            .transpose()?;
        Ok(Some(Event {
            last_event_id,
            data,
        }))
    }
}
