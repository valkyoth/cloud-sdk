use super::*;

spelling!(Effort, "Responses reasoning effort.",Low=>"low",Medium=>"medium",High=>"high");
spelling!(Detail, "Detail requested for a referenced image.",Low=>"low",High=>"high",Auto=>"auto");
spelling!(InputRole,"Author of a Responses message.",System=>"system",Developer=>"developer",User=>"user",Assistant=>"assistant");
spelling!(InputStatus,"Status of a Responses message.",InProgress=>"in_progress",Completed=>"completed",Incomplete=>"incomplete");
spelling!(Truncation,"Only disabled truncation is admitted.",Disabled=>"disabled");

/// Explicit input alternative; no output items or custom tool messages.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    /// Single user input.
    Text(&'a str),
    /// Message list.
    Messages(&'a [InputMessage<'a>]),
}

/// A Responses API message, distinct from a chat message.
#[derive(Clone, Copy)]
pub struct InputMessage<'a> {
    /// Originating role.
    pub role: InputRole,
    /// Nonempty ordered compatible parts.
    pub content: &'a [InputPart<'a>],
    /// Optional status.
    pub status: Option<InputStatus>,
}

/// A typed, inert Responses input.
#[derive(Clone, Copy)]
pub enum InputPart<'a> {
    /// Literal input text.
    Text(&'a str),
    /// Remote image or local data URL with specified detail.
    Image(&'a str, Detail),
    /// File data and optional filename.
    FileData(&'a str, Option<&'a str>),
    /// External file URL and optional filename.
    FileUrl(&'a str, Option<&'a str>),
}

impl InputPart<'_> {
    fn write(self, w: &mut Writer<'_>, vision: bool) -> Result<(), Error> {
        object(w, |o| match self {
            Self::Text(text) => {
                o.put("type", "input_text")?;
                o.put("text", text)
            }
            Self::Image(image, detail) => {
                if !vision {
                    return Err(Error::Unsupported);
                }
                url(image, true)?;
                o.put("type", "input_image")?;
                o.put("image_url", image)?;
                o.put("detail", detail)
            }
            Self::FileData(file, name) | Self::FileUrl(file, name) => {
                if file.is_empty()
                    || name.is_some_and(|s| {
                        s.is_empty() || s.contains(['/', '\\']) || s.chars().any(char::is_control)
                    })
                {
                    return Err(Error::Input);
                }
                o.put("type", "input_file")?;
                if matches!(self, Self::FileUrl(..)) {
                    url(file, false)?;
                    o.put("file_url", file)?;
                } else {
                    o.put("file_data", file)?;
                }
                o.optional("filename", name)
            }
        })
    }
}

/// Optional fields, including explicit rejection of contradictory compatibility entries.
#[derive(Clone, Copy, Default)]
pub struct ResponseOptions<'a> {
    /// Per-response output ceiling.
    pub max_output_tokens: Field<u32>,
    /// Listed by the schema but explicitly unsupported in the provider prose.
    pub instructions: Field<&'a str>,
    /// Optional reasoning profile.
    pub effort: Option<Effort>,
    /// The provider does not support storing conversation state.
    pub store: Option<bool>,
    /// Must agree with the selected execution mode.
    pub stream: Field<bool>,
    /// Sampling temperature.
    pub temperature: Field<f64>,
    /// Nested text output format.
    pub format: Option<Format<'a>>,
    /// Function declarations and selection.
    pub tools: Tools<'a>,
    /// Explicitly rejected on Responses; use chat for log probabilities.
    pub top_logprobs: Field<u8>,
    /// Sampling mass.
    pub top_p: Field<f64>,
    /// Only disabled truncation is supported.
    pub truncation: Field<Truncation>,
}

/// Stateless Responses API creation.
#[derive(Clone, Copy)]
pub struct ResponseRequest<'a> {
    /// The reviewed profile must select gpt-oss-120b for this pinned operation.
    pub model: LanguageModel<'a>,
    /// Input text or ordered messages.
    pub input: Input<'a>,
    /// Additional generation controls.
    pub options: ResponseOptions<'a>,
}

impl ResponseRequest<'_> {
    pub(in crate::generative) fn encode(
        &self,
        w: &mut Writer<'_>,
        limits: Limits,
        stream: bool,
    ) -> Result<(), Error> {
        let c = self.options;
        if self.model.id != "gpt-oss-120b"
            || c.store == Some(true)
            || c.instructions != Field::Absent
            || c.top_logprobs != Field::Absent
            || (c.effort.is_some() && !self.model.reasoning)
            || (c.format.is_some_and(|f| !matches!(f, Format::Text)) && !self.model.structured)
        {
            return Err(Error::Unsupported);
        }
        if c.stream.value().is_some_and(|v| v != stream) {
            return Err(Error::Input);
        }
        self.model.budget(c.max_output_tokens.value(), 1, limits)?;
        range(c.temperature, 0., 2.)?;
        range(c.top_p, 0., 1.)?;
        object(w, |o| {
            o.put("model", self.model.id)?;
            match self.input {
                Input::Text(text) => o.put("input", text)?,
                Input::Messages([]) => return Err(Error::Input),
                Input::Messages(messages) => o.value("input", |w| {
                    array(w, messages, |m, w| {
                        object(w, |entry| {
                            if m.content.is_empty() {
                                return Err(Error::Input);
                            }
                            entry.put("type", "message")?;
                            entry.put("role", m.role)?;
                            entry.optional("status", m.status)?;
                            entry.value("content", |w| {
                                array(w, m.content, |p, w| p.write(w, self.model.vision))
                            })
                        })
                    })
                })?,
            }
            o.field("max_output_tokens", c.max_output_tokens)?;
            if let Some(effort) = c.effort {
                o.nested("reasoning", |r| r.put("effort", effort))?;
            }
            o.optional("store", c.store)?;
            o.field("stream", if stream { Field::Value(true) } else { c.stream })?;
            o.field("temperature", c.temperature)?;
            if let Some(format) = c.format {
                o.nested("text", |t| t.nested("format", |f| format.write(f, false)))?;
            }
            c.tools.write(o, false, self.model.functions)?;
            o.field("top_p", c.top_p)?;
            o.field("truncation", c.truncation)
        })
    }
}
