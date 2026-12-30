use super::*;
use crate::generative::Operation;

/// Completion of the transport protocol, independent of HTTP delivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamStatus {
    /// A successful head or a frame was received. All output is provisional.
    Receiving,
    /// An error or cancelled read ended consumption. No reconnect is allowed.
    Interrupted,
    /// Required terminal evidence and a clean EOF have both been seen.
    Complete,
}

/// Accounting from one accepted frame. Missing usage is never counted as zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StreamUsage {
    /// Full token accounting.
    Tokens {
        /// Prompt or input tokens.
        input: u64,
        /// Generated tokens across all choices.
        output: u64,
        /// Checked sum.
        total: u64,
    },
    /// Reported input seconds.
    Duration(f64),
    /// Token pricing without a token count in the pinned audio schema.
    UnspecifiedTokens,
}

/// Progress for this stream only. Counts exclude the terminal marker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamProgress {
    /// Transport completion, not a billing decision.
    pub status: StreamStatus,
    /// Accepted output and usage events.
    pub events: usize,
    /// Aggregate bytes read, including framing and unconsumed bytes in the last chunk.
    pub bytes: usize,
    /// At most one authoritative usage observation.
    pub usage: Option<StreamUsage>,
    /// A choice stopped at the model's length limit.
    pub length_limited: bool,
}

impl StreamProgress {
    pub(in crate::generative) const fn new() -> Self {
        Self {
            status: StreamStatus::Receiving,
            events: 0,
            bytes: 0,
            usage: None,
            length_limited: false,
        }
    }
    /// True only for clean protocol completion without a reported length limit.
    /// Audio can complete with deltas and `[DONE]` alone. Check for an
    /// explicit `transcript.text.done` event if a final transcript is required.
    /// This does not imply that tools have been run or results are correct.
    #[must_use]
    pub fn full_output(self) -> bool {
        self.status == StreamStatus::Complete && !self.length_limited
    }
}

pub(in crate::generative) struct Protocol {
    operation: Operation,
    model: Text,
    id: Option<Text>,
    count: u8,
    maximum: u64,
    require_usage: bool,
    finished: u128,
    output_choices: u128,
    tools: u128,
    has_output: bool,
    sealed: bool,
    response_in_progress: bool,
    open_items: Vec<Text>,
    unidentified_item: bool,
    pub(super) done: bool,
}

impl Protocol {
    pub(in crate::generative) fn new(req: Request<'_>) -> Result<Self, Error> {
        let (model, count, maximum, require_usage) = match req {
            Request::ChatStream(input) => {
                let options = input.options;
                (
                    input.model.id,
                    options.n.value().unwrap_or(1),
                    options
                        .max_completion_tokens
                        .value()
                        .or(options.max_tokens.value())
                        .unwrap_or(input.model.max_output),
                    options.stream_options.value().and_then(|o| o.include_usage) == Some(true),
                )
            }
            Request::ResponseStream(input) => (
                input.model.id,
                1,
                input
                    .options
                    .max_output_tokens
                    .value()
                    .unwrap_or(input.model.max_output),
                false,
            ),
            Request::AudioStream(input) => (input.model, 1, 0, false),
            _ => return Err(Error::Binding),
        };
        Ok(Self {
            operation: req.operation(),
            model: Text::copy_from(model)?,
            id: None,
            count,
            maximum: u64::from(maximum)
                .checked_mul(u64::from(count))
                .ok_or(Error::Limit)?,
            require_usage,
            finished: 0,
            output_choices: 0,
            tools: 0,
            has_output: false,
            sealed: false,
            response_in_progress: false,
            open_items: Vec::new(),
            unidentified_item: false,
            done: false,
        })
    }

    fn identity(&mut self, model: &Text, id: &Text) -> Result<(), Error> {
        if id.matches("") || !model.inspect(|actual| self.model.matches(actual)) {
            return Err(Error::Schema);
        }
        match &self.id {
            Some(first) if !id.inspect(|value| first.matches(value)) => return Err(Error::Schema),
            Some(_) => {}
            None => self.id = Some(id.inspect(Text::copy_from)?),
        }
        Ok(())
    }

    fn accounting(&self, input: u64, output: u64, total: u64) -> Result<StreamUsage, Error> {
        if input.checked_add(output) != Some(total) {
            return Err(Error::Schema);
        }
        if output > self.maximum {
            return Err(Error::Limit);
        }
        Ok(StreamUsage::Tokens {
            input,
            output,
            total,
        })
    }

    fn track_item(&mut self, item: &OutputItem) -> Result<(), Error> {
        const MAX_OPEN_ITEMS: usize = 128;
        let Some(status) = item.status else {
            return Ok(());
        };
        if status == GenerationStatus::Incomplete {
            return Err(Error::Incomplete);
        }
        let Some(id) = item.id.as_ref().filter(|id| !id.matches("")) else {
            // No later completion can be attributed to an anonymous start.
            self.unidentified_item |= status == GenerationStatus::InProgress;
            return Ok(());
        };
        let position = id.inspect(|s| self.open_items.iter().position(|open| open.matches(s)));
        match (status, position) {
            (GenerationStatus::InProgress, None) => {
                if self.open_items.len() >= MAX_OPEN_ITEMS {
                    return Err(Error::Limit);
                }
                self.open_items.try_reserve(1).map_err(|_| Error::Limit)?;
                self.open_items.push(id.inspect(Text::copy_from)?);
            }
            (GenerationStatus::Completed, Some(index)) => {
                self.open_items.swap_remove(index);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn frame(
        &mut self,
        value: &Value,
        name: &str,
        progress: &mut StreamProgress,
    ) -> Result<EventData, Error> {
        if self.sealed || progress.usage.is_some() {
            return Err(Error::Schema);
        }
        match self.operation {
            Operation::CreateChatCompletionSse
                if matches!(name, "message" | "chat.completion.chunk") =>
            {
                let chat = ChatChunk::parse(value)?;
                self.identity(&chat.model, &chat.id)?;
                self.chat(&chat, progress)?;
                Ok(EventData::Chat(chat))
            }
            Operation::CreateResponseSse
                if matches!(
                    name,
                    "message" | "response" | "response.completed" | "response.in_progress"
                ) =>
            {
                let result = ResponseChunk::parse(value)?;
                self.identity(&result.model, &result.id)?;
                if name == "response.completed"
                    && result.status != Some(GenerationStatus::Completed)
                {
                    return Err(Error::Schema);
                }
                if name == "response.in_progress"
                    && result.status != Some(GenerationStatus::InProgress)
                {
                    return Err(Error::Schema);
                }
                for item in &result.output {
                    self.track_item(item)?;
                }
                self.has_output |= result.output.iter().any(|item| match item.kind {
                    ItemKind::Message => item.content.as_ref().is_some_and(|c| !c.is_empty()),
                    ItemKind::FunctionCall => item.name.is_some() || item.arguments.is_some(),
                    ItemKind::Reasoning => item.id.is_some() || item.content.is_some(),
                });
                // A chunk may finish an item without updating the response status.
                if let Some(status) = result.status {
                    self.sealed = status == GenerationStatus::Completed;
                    self.response_in_progress = status == GenerationStatus::InProgress;
                }
                if let Some(usage) = &result.usage {
                    progress.usage = Some(self.accounting(
                        usage.input_tokens,
                        usage.output_tokens,
                        usage.total_tokens,
                    )?);
                }
                Ok(EventData::Response(result))
            }
            Operation::CreateAudioTranscriptionSse => {
                let audio = AudioChunk::parse(value)?;
                if !audio.kind.inspect(|kind| {
                    matches!(kind, "transcript.text.delta" | "transcript.text.done")
                }) || (name != "message" && !audio.kind.matches(name))
                    || (audio.kind.matches("transcript.text.delta") && audio.delta.is_none())
                    || (audio.delta.is_none() && audio.text.is_none() && audio.usage.is_none())
                {
                    return Err(Error::Schema);
                }
                self.has_output |= audio.delta.is_some() || audio.text.is_some();
                self.sealed = audio.kind.matches("transcript.text.done");
                if let Some(usage) = &audio.usage {
                    usage.validate()?;
                    progress.usage = Some(match usage.kind {
                        UsageKind::Duration => {
                            StreamUsage::Duration(usage.seconds.ok_or(Error::Schema)?)
                        }
                        UsageKind::Tokens => StreamUsage::UnspecifiedTokens,
                    });
                }
                Ok(EventData::Audio(audio))
            }
            _ => Err(Error::Schema),
        }
    }

    fn chat(&mut self, chat: &ChatChunk, progress: &mut StreamProgress) -> Result<(), Error> {
        let mut current = 0u128;
        for choice in &chat.choices {
            if choice.index >= self.count {
                return Err(Error::Schema);
            }
            let bit = 1u128
                .checked_shl(u32::from(choice.index))
                .ok_or(Error::Schema)?;
            if (self.finished | current) & bit != 0
                || (choice.delta.is_some() && choice.message.is_some())
            {
                return Err(Error::Schema);
            }
            current |= bit;
            if let Some(message) = &choice.message {
                let calls = message.tool_calls.as_deref().unwrap_or_default();
                if calls.len() > 128 {
                    return Err(Error::Limit);
                }
                if !calls.is_empty() {
                    self.tools |= bit;
                }
                if message.content.is_some() || message.reasoning_content.is_some() {
                    self.output_choices |= bit;
                }
            } else if let Some(delta) = &choice.delta {
                if delta.content.is_some() || delta.reasoning_content.is_some() {
                    self.output_choices |= bit;
                }
                if let Some(calls) = &delta.tool_calls {
                    let mut seen = 0u128;
                    for tool in calls {
                        let slot = 1u128
                            .checked_shl(u32::from(tool.index))
                            .ok_or(Error::Schema)?;
                        if seen & slot != 0 {
                            return Err(Error::Schema);
                        }
                        seen |= slot;
                        if tool
                            .function
                            .as_ref()
                            .is_some_and(|f| f.name.is_some() || f.arguments.is_some())
                        {
                            self.tools |= bit;
                        }
                    }
                }
            } else if choice.finish_reason.is_none() {
                return Err(Error::Schema);
            }
            if let Some(reason) = choice.finish_reason {
                if (reason == FinishReason::ToolCalls && self.tools & bit == 0)
                    || (self.output_choices | self.tools) & bit == 0
                {
                    return Err(Error::Schema);
                }
                self.finished |= bit;
                progress.length_limited |= reason == FinishReason::Length;
            }
        }
        self.has_output |= !chat.choices.is_empty();
        if let Some(usage) = &chat.usage {
            if self.finished.count_ones() != u32::from(self.count)
                || (self.require_usage && !chat.choices.is_empty())
            {
                return Err(Error::Schema);
            }
            progress.usage = Some(self.accounting(
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.total_tokens,
            )?);
        } else if chat.choices.is_empty() {
            return Err(Error::Schema);
        }
        Ok(())
    }

    pub(super) fn terminal(&self, progress: &StreamProgress) -> Result<(), Error> {
        if !self.has_output
            || self.response_in_progress
            || !self.open_items.is_empty()
            || self.unidentified_item
            || (self.require_usage && progress.usage.is_none())
            || (self.operation == Operation::CreateChatCompletionSse
                && self.finished.count_ones() != u32::from(self.count))
        {
            return Err(Error::Incomplete);
        }
        Ok(())
    }
    pub(in crate::generative) const fn ended(&self) -> bool {
        self.done
    }
}
