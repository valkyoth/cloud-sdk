use super::*;
use crate::generative::{Chat, ResponseRequest, Schema};

/// Protected token spelling, including bytes split across UTF-8 boundaries.
pub struct TokenBytes(cloud_sdk_sanitization::SecretBoxBytes);

impl TokenBytes {
    /// Observe the original bytes without returning a reference to their owner.
    pub fn inspect<R>(&self, f: impl FnOnce(&[u8]) -> R) -> R {
        self.0.with_secret(f)
    }
}

impl Parse for TokenBytes {
    fn parse(value: &Value) -> Result<Self, Error> {
        let values = value.array()?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(values.len())
            .map_err(|_| Error::Limit)?;
        bytes.resize(values.len(), 0);
        let mut guard = cloud_sdk_sanitization::SecretBuffer::new(&mut bytes);
        for (byte, source) in guard.as_mut_slice().iter_mut().zip(values) {
            *byte = u8::parse(source)?;
        }
        cloud_sdk_sanitization::SecretBoxBytes::try_from_slice(guard.as_slice(), 8192)
            .map(Self)
            .map_err(|_| Error::Limit)
    }
}

tag!(Assistant,"Assistant role.", Assistant=>"assistant");
tag!(FunctionType,"Only function tools are supported.", Function=>"function");
tag!(CompletionType,"Synchronous chat completion.", Completion=>"chat.completion");
tag!(FinishReason,"Why generation stopped.", Stop=>"stop",Length=>"length",ToolCalls=>"tool_calls");
tag!(ResponseType,"Stateless response object.", Response=>"response");
tag!(GenerationStatus,"Generation state, not an HTTP success indication.",
    InProgress=>"in_progress",Completed=>"completed",Incomplete=>"incomplete");
tag!(ItemKind,"Output item discriminator.",Message=>"message",FunctionCall=>"function_call",Reasoning=>"reasoning");
tag!(OutputKind,"Response content discriminator.",OutputText=>"output_text");
tag!(FormatType,"Output format discriminator.",Text=>"text",JsonSchema=>"json_schema",JsonObject=>"json_object");

record!(FunctionCall,"Untrusted model output. For `FinishReason::Length`, arguments are unvalidated, possibly truncated text. Never executed by the SDK.",
    name:Text=>"name",arguments:Text=>"arguments");
record!(ToolCall,"One assistant call requiring caller review.",
    id:Text=>"id",kind:FunctionType=>"type",function:FunctionCall=>"function");
record!(AssistantMessage,"Assistant text, reasoning or function calls.",
    role:Assistant=>"role",content:Option<Text> =>"content",reasoning_content:Option<Text> =>"reasoning_content",
    tool_calls:Option<Vec<ToolCall>> =>"tool_calls");
record!(Candidate,"An alternative token and its log probability.",
    token:Text=>"token",logprob:f64=>"logprob",bytes:Field<TokenBytes> =>"bytes");
record!(TokenProbability,"One generated token and optional alternatives.",
    token:Text=>"token",logprob:f64=>"logprob",bytes:Field<TokenBytes> =>"bytes",
    top_logprobs:Option<Vec<Candidate>> =>"top_logprobs");
record!(Probabilities,"Log probabilities by output kind.",
    content:Field<Vec<TokenProbability>> =>"content",refusal:Field<Vec<TokenProbability>> =>"refusal");
record!(Choice,"One choice in a synchronous conversation.",
    index:u64=>"index",message:AssistantMessage=>"message",logprobs:Field<Probabilities> =>"logprobs",
    finish_reason:FinishReason=>"finish_reason");
record!(ReasoningTokens,"Reasoning token details.",
    reasoning_tokens:Option<u64> =>"reasoning_tokens");
record!(PromptTokens,"Audio and cache-hit counts.",
    audio_tokens:Option<u64> =>"audio_tokens",cached_tokens:Option<u64> =>"cached_tokens");
record!(ChatUsage,"Chat accounting; treat partial streams separately.",
    prompt_tokens:u64=>"prompt_tokens",total_tokens:u64=>"total_tokens",completion_tokens:u64=>"completion_tokens",
    completion_tokens_details:Field<ReasoningTokens> =>"completion_tokens_details",
    prompt_tokens_details:Field<PromptTokens> =>"prompt_tokens_details");
record!(ChatResult,"A checked chat completion. Tool requests are data.",
    id:Text=>"id",object:CompletionType=>"object",created:Option<u64> =>"created",
    model:Text=>"model",choices:Vec<Choice> =>"choices",usage:Option<ChatUsage> =>"usage");

record!(InputTokens,"Cache-hit accounting.",
    cached_tokens:Option<u64> =>"cached_tokens");
record!(ResponseUsage,"Responses accounting.",
    input_tokens:u64=>"input_tokens",input_tokens_details:Field<InputTokens> =>"input_tokens_details",
    output_tokens:u64=>"output_tokens",output_tokens_details:Field<ReasoningTokens> =>"output_tokens_details",
    total_tokens:u64=>"total_tokens");
record!(ResponseFormat,"Output shape reported by the model.",
    kind:FormatType=>"type");
record!(ResponseText,"Optional text format.",
    format:Option<ResponseFormat> =>"format");

/// A provider annotation has no declared fields in the pinned schema.
#[derive(Debug)]
pub struct Annotation;
impl Parse for Annotation {
    fn parse(value: &Value) -> Result<Self, Error> {
        if value.kind() != Kind::Object {
            return Err(Error::Schema);
        }
        Ok(Self)
    }
}

record!(OutputPart,"One generated content item.",kind:OutputKind=>"type",
    text:Text=>"text",annotations:Option<Vec<Annotation>> =>"annotations");
record!(OutputItem,"Message, function call or reasoning output. Not a new input.",
    role:Option<Assistant> =>"role",kind:ItemKind=>"type",id:Option<Text> =>"id",
    status:Option<GenerationStatus> =>"status",content:Option<Vec<OutputPart>> =>"content",
    call_id:Option<Text> =>"call_id",name:Option<Text> =>"name",arguments:Option<Text> =>"arguments");
record!(ResponseResult,"Stateless result with its explicit completion state.",
    id:Text=>"id",object:ResponseType=>"object",created_at:Option<u64> =>"created_at",
    status:GenerationStatus=>"status",model:Text=>"model",output:Vec<OutputItem> =>"output",
    text:Option<ResponseText> =>"text",usage:Option<ResponseUsage> =>"usage");

fn call_name(name: &Text) -> Result<(), Error> {
    name.inspect(super::super::input::function_name)
        .map_err(|_| Error::Schema)
}

fn call(name: &Text, arguments: &Text) -> Result<(), Error> {
    call_name(name)?;
    arguments.inspect(|s| Schema::new(s).map(|_| ()))
}

pub(super) fn chat(value: &Value, req: &Chat<'_>) -> Result<ChatResult, Error> {
    let result = ChatResult::parse(value)?;
    let count = req.options.n.value().unwrap_or(1);
    if !result.model.matches(req.model.id) || result.choices.len() != usize::from(count) {
        return Err(Error::Schema);
    }
    for (pos, c) in result.choices.iter().enumerate() {
        if c.index >= u64::from(count)
            || result.choices.iter().take(pos).any(|p| p.index == c.index)
        {
            return Err(Error::Schema);
        }
        let calls = c.message.tool_calls.as_deref().unwrap_or_default();
        if (calls.is_empty()
            && c.message.content.is_none()
            && c.message.reasoning_content.is_none())
            || (c.finish_reason == FinishReason::ToolCalls && calls.is_empty())
            || calls.len() > 128
        {
            return Err(Error::Schema);
        }
        for item in calls {
            if c.finish_reason == FinishReason::Length {
                call_name(&item.function.name)?;
            } else {
                call(&item.function.name, &item.function.arguments)?;
            }
        }
    }
    if let Some(usage) = &result.usage {
        let max = req
            .options
            .max_completion_tokens
            .value()
            .or(req.options.max_tokens.value())
            .unwrap_or(req.model.max_output);
        if usage.prompt_tokens.checked_add(usage.completion_tokens) != Some(usage.total_tokens)
            || usage.completion_tokens > u64::from(max).saturating_mul(u64::from(count))
        {
            return Err(Error::Schema);
        }
    }
    Ok(result)
}

pub(super) fn response(value: &Value, req: &ResponseRequest<'_>) -> Result<ResponseResult, Error> {
    let result = ResponseResult::parse(value)?;
    if !result.model.matches(req.model.id) || result.output.is_empty() {
        return Err(Error::Schema);
    }
    for item in &result.output {
        match item.kind {
            ItemKind::FunctionCall => {
                if item.call_id.is_none() {
                    return Err(Error::Schema);
                }
                call(
                    item.name.as_ref().ok_or(Error::Schema)?,
                    item.arguments.as_ref().ok_or(Error::Schema)?,
                )?;
            }
            ItemKind::Message if item.content.is_none() => return Err(Error::Schema),
            _ => {}
        }
    }
    if let Some(usage) = &result.usage
        && (usage.input_tokens.checked_add(usage.output_tokens) != Some(usage.total_tokens)
            || usage.output_tokens
                > u64::from(
                    req.options
                        .max_output_tokens
                        .value()
                        .unwrap_or(req.model.max_output),
                ))
    {
        return Err(Error::Schema);
    }
    Ok(result)
}
