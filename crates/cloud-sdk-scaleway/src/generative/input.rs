use super::{
    Error, Limits,
    encode::{Encode, Object, Writer, array, object},
};
use crate::wire::json;
use cloud_sdk_sanitization::SecretBuffer;

macro_rules! spelling {
    ($name:ident, $docs:literal, $($variant:ident => $text:literal),+ $(,)?) => {
        #[doc = $docs]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $name {
            $(#[doc = concat!("Wire value: `", $text, "`.")] $variant,)+
        }
        impl $name {
            pub(in crate::generative) const fn wire(self)->&'static str {
                match self {$(Self::$variant => $text,)+}
            }
        }
        impl Encode for $name {
            fn write(&self,out:&mut Writer<'_>)->Result<(), Error>{
                out.json_string(self.wire())
            }
        }
    };
}

mod audio;
mod batch;
mod chat;
mod response;
mod vectors;
pub use audio::*;
pub use batch::*;
pub use chat::*;
pub use response::*;
pub use vectors::*;

/// Distinguish omission from a deliberate null on nullable schema fields.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Field<T> {
    /// Do not send this key.
    #[default]
    Absent,
    /// Send JSON null.
    Null,
    /// Send the supplied non-null value.
    Value(T),
}

impl<T> Field<T> {
    pub(super) fn value(self) -> Option<T> {
        if let Self::Value(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

/// A reviewed generation capability profile obtained independently of model output.
/// The model listing alone cannot assert these capabilities.
#[derive(Clone, Copy)]
pub struct LanguageModel<'a> {
    /// Model identifier, not a deployment name or URL.
    pub id: &'a str,
    /// Per-choice serverless generation ceiling for this model.
    pub max_output: u32,
    /// May accept image references.
    pub vision: bool,
    /// May accept audio content parts.
    pub audio: bool,
    /// May receive function definitions or calls.
    pub functions: bool,
    /// Supports structured JSON output.
    pub structured: bool,
    /// Supports a reasoning effort selection.
    pub reasoning: bool,
}

impl LanguageModel<'_> {
    fn budget(self, requested: Option<u32>, n: u8, limits: Limits) -> Result<(), Error> {
        model(self.id)?;
        let tokens = requested.unwrap_or(self.max_output);
        if tokens == 0
            || tokens > self.max_output
            || tokens
                .checked_mul(u32::from(n))
                .is_none_or(|v| v > limits.output_tokens)
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
}

pub(super) fn model(value: &str) -> Result<(), Error> {
    if value.is_empty()
        || value.len() > 256
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
        || value.contains("://")
    {
        return Err(Error::Input);
    }
    Ok(())
}

pub(super) fn range(value: Field<f64>, low: f64, high: f64) -> Result<(), Error> {
    if value.value().is_some_and(|v| !(low..=high).contains(&v)) {
        return Err(Error::Input);
    }
    Ok(())
}

pub(super) fn function_name(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(Error::Input);
    }
    Ok(())
}

/// A schema object, **not** an arbitrary request or a validated output contract.
#[derive(Clone, Copy)]
pub struct Schema<'a>(&'a str);

impl<'a> Schema<'a> {
    /// Admits only a bounded JSON object with unique decoded keys.
    pub fn new(source: &'a str) -> Result<Self, Error> {
        if json::decode(source.as_bytes(), 1_048_576)?.kind() != json::Kind::Object {
            return Err(Error::Schema);
        }
        Ok(Self(source))
    }
}
impl Encode for Schema<'_> {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        out.string(self.0)
    }
}

/// Output shape. Model results still require independent validation.
#[derive(Clone, Copy)]
pub enum Format<'a> {
    /// Plain text.
    Text,
    /// Legacy JSON object mode.
    JsonObject,
    /// Structured response with the operation's exact schema nesting.
    JsonSchema {
        /// Short schema identifier.
        name: &'a str,
        /// Optional model guidance.
        description: Option<&'a str>,
        /// Validated JSON schema object.
        schema: Schema<'a>,
        /// Responses supports strict true, not false.
        strict: Field<bool>,
    },
}

impl Format<'_> {
    fn write(self, out: &mut Object<'_, '_>, chat: bool) -> Result<(), Error> {
        match self {
            Self::Text => out.put("type", "text"),
            Self::JsonObject => out.put("type", "json_object"),
            Self::JsonSchema {
                name,
                description,
                schema,
                strict,
            } => {
                function_name(name)?;
                if !chat && strict.value() == Some(false) {
                    return Err(Error::Unsupported);
                }
                out.put("type", "json_schema")?;
                let fields = |o: &mut Object<'_, '_>| {
                    o.put("name", name)?;
                    o.optional("description", description)?;
                    o.put("schema", schema)?;
                    o.field("strict", strict)
                };
                if chat {
                    out.nested("json_schema", fields)
                } else {
                    fields(out)
                }
            }
        }
    }
}

/// Function declaration only. The SDK never executes a requested call.
#[derive(Clone, Copy)]
pub struct Function<'a> {
    /// ASCII letters, digits, underscore or hyphen, up to 64 bytes.
    pub name: &'a str,
    /// Description for the model.
    pub description: Option<&'a str>,
    /// JSON schema for parameters.
    pub parameters: Option<Schema<'a>>,
    /// May be ignored by the service; validate returned arguments.
    pub strict: Field<bool>,
}

/// Function-selection policy.
#[derive(Clone, Copy)]
pub enum ToolChoice<'a> {
    /// Never call tools.
    None,
    /// The model decides.
    Auto,
    /// At least one call.
    Required,
    /// Require the named declared function.
    Function(&'a str),
}

/// Tool fields common to both language endpoints.
#[derive(Clone, Copy, Default)]
pub struct Tools<'a> {
    /// Optional list of at most 128 functions.
    pub functions: Option<&'a [Function<'a>]>,
    /// Optional selection constraint.
    pub choice: Option<ToolChoice<'a>>,
    /// The service may ignore false.
    pub parallel: Option<bool>,
}

impl Tools<'_> {
    fn write(self, o: &mut Object<'_, '_>, chat: bool, enabled: bool) -> Result<(), Error> {
        let list = self.functions.unwrap_or_default();
        if !enabled
            && (self.functions.is_some() || self.parallel.is_some() || self.choice.is_some())
        {
            return Err(Error::Unsupported);
        }
        if list.len() > 128 {
            return Err(Error::Limit);
        }
        for (i, function) in list.iter().enumerate() {
            function_name(function.name)?;
            if list.iter().take(i).any(|prev| prev.name == function.name) {
                return Err(Error::Input);
            }
        }
        if self.functions.is_some() {
            o.value("tools", |w| {
                array(w, list, |f, w| {
                    object(w, |tool| {
                        tool.put("type", "function")?;
                        let fields = |s: &mut Object<'_, '_>| {
                            s.put("name", f.name)?;
                            s.optional("description", f.description)?;
                            s.optional("parameters", f.parameters)?;
                            s.field("strict", f.strict)
                        };
                        if chat {
                            tool.nested("function", fields)
                        } else {
                            fields(tool)
                        }
                    })
                })
            })?;
        }
        match self.choice {
            None => {}
            Some(ToolChoice::None) => o.put("tool_choice", "none")?,
            Some(_) if list.is_empty() => return Err(Error::Input),
            Some(ToolChoice::Auto) => o.put("tool_choice", "auto")?,
            Some(ToolChoice::Required) => o.put("tool_choice", "required")?,
            Some(ToolChoice::Function(name)) => {
                if !list.iter().any(|f| f.name == name) {
                    return Err(Error::Input);
                }
                o.nested("tool_choice", |v| {
                    v.put("type", "function")?;
                    v.nested("function", |f| f.put("name", name))
                })?;
            }
        }
        o.optional("parallel_tool_calls", self.parallel)
    }
}

fn base64(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.len() > 8_388_608 {
        return Err(Error::Limit);
    }
    let mut buffer = alloc::vec::Vec::new();
    buffer
        .try_reserve_exact(value.len())
        .map_err(|_| Error::Limit)?;
    buffer.resize(value.len(), 0);
    let mut guarded = SecretBuffer::new(&mut buffer);
    base64_ng::STANDARD
        .decode_slice(value.as_bytes(), guarded.as_mut_slice())
        .map_err(|_| Error::Input)?;
    Ok(())
}

fn url(value: &str, image: bool) -> Result<(), Error> {
    if let Some(data) = value.strip_prefix("data:image/").filter(|_| image) {
        let (kind, encoded) = data.split_once(";base64,").ok_or(Error::Input)?;
        if !matches!(kind, "png" | "jpeg" | "webp" | "gif") {
            return Err(Error::Unsupported);
        }
        return base64(encoded);
    }
    let rest = value.strip_prefix("https://").ok_or(Error::Input)?;
    let (host, _) = rest.split_once('/').ok_or(Error::Input)?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        || rest.contains(['\\', '#'])
        || !rest.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(Error::Input);
    }
    Ok(())
}
