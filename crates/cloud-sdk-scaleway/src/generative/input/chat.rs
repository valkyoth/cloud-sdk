use super::*;

spelling!(ChatEffort,"Chat reasoning effort.", None=>"none",Low=>"low",Medium=>"medium",High=>"high");
spelling!(AudioEncoding,"Chat input audio format.", Wav=>"wav",Mp3=>"mp3");

/// One chat content component.
#[derive(Clone, Copy)]
pub enum ChatPart<'a> {
    /// Literal message text.
    Text(&'a str),
    /// An inert HTTPS or base64 data reference for the model.
    Image(&'a str),
    /// Encoded local audio and its declared format.
    Audio(&'a str, AudioEncoding),
}

/// Scalar text and the ordered part alternative use the same content key.
#[derive(Clone, Copy)]
pub enum Content<'a> {
    /// Literal text.
    Text(&'a str),
    /// Nonempty ordered parts.
    Parts(&'a [ChatPart<'a>]),
}

/// A previously generated tool call submitted as conversation context.
#[derive(Clone, Copy)]
pub struct PriorCall<'a> {
    /// Correlation identifier.
    pub id: &'a str,
    /// Function name.
    pub name: &'a str,
    /// Validated JSON arguments, encoded as a string on the wire.
    pub arguments: Schema<'a>,
}

/// Only an assistant can supply calls instead of content.
#[derive(Clone, Copy)]
pub enum Message<'a> {
    /// System instruction.
    System(Content<'a>),
    /// User message, optionally multimodal.
    User(Content<'a>),
    /// Earlier assistant content.
    Assistant(Content<'a>),
    /// Earlier assistant calls.
    Calls(&'a [PriorCall<'a>]),
    /// Explicit tool result paired with the original call ID.
    Tool(&'a str, Content<'a>),
}

impl Message<'_> {
    fn write(self, w: &mut Writer<'_>, model: LanguageModel<'_>) -> Result<(), Error> {
        object(w, |o| {
            let (role, content) = match self {
                Self::System(c) => ("system", c),
                Self::User(c) => ("user", c),
                Self::Assistant(c) => ("assistant", c),
                Self::Calls(calls) => {
                    if !model.functions || calls.is_empty() || calls.len() > 128 {
                        return Err(Error::Input);
                    }
                    o.put("role", "assistant")?;
                    return o.value("tool_calls", |w| {
                        array(w, calls, |call, w| {
                            object(w, |c| {
                                function_name(call.name)?;
                                if call.id.is_empty() {
                                    return Err(Error::Input);
                                }
                                c.put("id", call.id)?;
                                c.put("type", "function")?;
                                c.nested("function", |f| {
                                    f.put("name", call.name)?;
                                    f.put("arguments", call.arguments.0)
                                })
                            })
                        })
                    });
                }
                Self::Tool(id, c) => {
                    if !model.functions || id.is_empty() {
                        return Err(Error::Input);
                    }
                    o.put("tool_call_id", id)?;
                    ("tool", c)
                }
            };
            o.put("role", role)?;
            match content {
                Content::Text(value) => o.put("content", value),
                Content::Parts([]) => Err(Error::Input),
                Content::Parts(parts) => o.value("content", |w| {
                    array(w, parts, |part, w| {
                        object(w, |p| match *part {
                            ChatPart::Text(text) => {
                                p.put("type", "text")?;
                                p.put("text", text)
                            }
                            ChatPart::Image(image) if role == "user" && model.vision => {
                                url(image, true)?;
                                p.put("type", "image_url")?;
                                p.nested("image_url", |u| u.put("url", image))
                            }
                            ChatPart::Audio(data, format) if role == "user" && model.audio => {
                                base64(data)?;
                                p.put("type", "input_audio")?;
                                p.nested("input_audio", |a| {
                                    a.put("data", data)?;
                                    a.put("format", format)
                                })
                            }
                            _ => Err(Error::Unsupported),
                        })
                    })
                }),
            }
        })
    }
}

/// Stop when any supplied literal is generated.
#[derive(Clone, Copy)]
pub enum Stop<'a> {
    /// One string.
    One(&'a str),
    /// Between one and four strings.
    Any(&'a [&'a str]),
}
impl Encode for Stop<'_> {
    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        match self {
            Self::One(text) if !text.is_empty() => w.json_string(text),
            Self::Any(items)
                if (1..=4).contains(&items.len()) && items.iter().all(|s| !s.is_empty()) =>
            {
                items.write(w)
            }
            _ => Err(Error::Input),
        }
    }
}

/// Unique tokenizer IDs and signed weights from -100 through 100.
#[derive(Clone, Copy)]
pub struct Bias<'a>(pub &'a [(u32, i8)]);
impl Encode for Bias<'_> {
    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        if self.0.len() > 512 {
            return Err(Error::Limit);
        }
        w.byte(b'{')?;
        for (i, (id, bias)) in self.0.iter().enumerate() {
            if !(-100..=100).contains(bias) || self.0.iter().take(i).any(|(other, _)| other == id) {
                return Err(Error::Input);
            }
            if i != 0 {
                w.byte(b',')?;
            }
            w.byte(b'"')?;
            id.write(w)?;
            w.string("\":")?;
            bias.write(w)?;
        }
        w.byte(b'}')
    }
}

/// Chat streaming options. No unsupported obfuscation field.
#[derive(Clone, Copy, Default)]
pub struct StreamOptions {
    /// Request usage evidence.
    pub include_usage: Option<bool>,
}
impl Encode for StreamOptions {
    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        object(w, |o| o.optional("include_usage", self.include_usage))
    }
}

/// Optional OpenaiApi chat parameters. Default omits every option.
#[derive(Clone, Copy, Default)]
pub struct ChatOptions<'a> {
    /// Current output cap per choice.
    pub max_completion_tokens: Field<u32>,
    /// Deprecated total token ceiling, mutually exclusive with the current cap.
    pub max_tokens: Field<u32>,
    /// Repetition weight from -2 through 2.
    pub frequency_penalty: Field<f64>,
    /// Per-token bias.
    pub logit_bias: Field<Bias<'a>>,
    /// Return token probabilities.
    pub logprobs: Field<bool>,
    /// Number of choices, from 1 through 128.
    pub n: Field<u8>,
    /// Presence weight from -2 through 2.
    pub presence_penalty: Field<f64>,
    /// Model-specific reasoning profile.
    pub reasoning_effort: Option<ChatEffort>,
    /// Structured or plain output.
    pub response_format: Option<Format<'a>>,
    /// Optional seed, not a determinism guarantee.
    pub seed: Field<i64>,
    /// Stop sequences.
    pub stop: Field<Stop<'a>>,
    /// Mode must match the selected endpoint variant.
    pub stream: Field<bool>,
    /// Allowed for streaming only.
    pub stream_options: Field<StreamOptions>,
    /// Sampling temperature from 0 through 2.
    pub temperature: Field<f64>,
    /// Function definitions and selection.
    pub tools: Tools<'a>,
    /// From 0 through 20, requires logprobs.
    pub top_logprobs: Field<u8>,
    /// Probability mass from 0 through 1.
    pub top_p: Field<f64>,
}

/// Create a chat completion from the complete, caller-owned conversation.
#[derive(Clone, Copy)]
pub struct Chat<'a> {
    /// Independently reviewed model capabilities.
    pub model: LanguageModel<'a>,
    /// Ordered, nonempty conversation.
    pub messages: &'a [Message<'a>],
    /// Optional generation controls.
    pub options: ChatOptions<'a>,
}

impl Chat<'_> {
    pub(in crate::generative) fn encode(
        &self,
        w: &mut Writer<'_>,
        limits: Limits,
        stream: bool,
    ) -> Result<(), Error> {
        let c = self.options;
        let n = c.n.value().unwrap_or(1);
        if self.messages.is_empty()
            || !(1..=128).contains(&n)
            || (c.max_tokens != Field::Absent && c.max_completion_tokens != Field::Absent)
            || c.top_logprobs
                .value()
                .is_some_and(|v| v > 20 || c.logprobs.value() != Some(true))
            || c.stream.value().is_some_and(|v| v != stream)
            || (!stream && c.stream_options.value().is_some())
        {
            return Err(Error::Input);
        }
        self.model.budget(
            c.max_completion_tokens.value().or(c.max_tokens.value()),
            n,
            limits,
        )?;
        range(c.frequency_penalty, -2., 2.)?;
        range(c.presence_penalty, -2., 2.)?;
        range(c.temperature, 0., 2.)?;
        range(c.top_p, 0., 1.)?;
        if (c.reasoning_effort.is_some() && !self.model.reasoning)
            || (c
                .response_format
                .is_some_and(|f| !matches!(f, Format::Text))
                && !self.model.structured)
            || (c.logit_bias.value().is_some() && self.model.id == "qwen3.5-397b-a17b")
            || matches!(
                (self.model.id, c.reasoning_effort),
                (
                    "mistral-medium-3.5-128b",
                    Some(ChatEffort::Low | ChatEffort::Medium)
                ) | ("gpt-oss-120b", Some(ChatEffort::None))
            )
        {
            return Err(Error::Unsupported);
        }
        object(w, |o| {
            o.put("model", self.model.id)?;
            o.value("messages", |w| {
                array(w, self.messages, |m, w| m.write(w, self.model))
            })?;
            o.field("max_completion_tokens", c.max_completion_tokens)?;
            o.field("max_tokens", c.max_tokens)?;
            o.field("frequency_penalty", c.frequency_penalty)?;
            o.field("logit_bias", c.logit_bias)?;
            o.field("logprobs", c.logprobs)?;
            o.field("n", c.n)?;
            o.field("presence_penalty", c.presence_penalty)?;
            o.optional("reasoning_effort", c.reasoning_effort)?;
            if let Some(format) = c.response_format {
                o.nested("response_format", |s| format.write(s, true))?;
            }
            o.field("seed", c.seed)?;
            o.field("stop", c.stop)?;
            o.field("stream", if stream { Field::Value(true) } else { c.stream })?;
            o.field("stream_options", c.stream_options)?;
            o.field("temperature", c.temperature)?;
            c.tools.write(o, true, self.model.functions)?;
            o.field("top_logprobs", c.top_logprobs)?;
            o.field("top_p", c.top_p)
        })
    }
}
