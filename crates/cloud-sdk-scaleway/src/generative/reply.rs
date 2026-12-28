use super::{Error, Field, Request, prepare::Context};
use crate::wire::json::{self, Kind, Value};
use alloc::vec::Vec;
use cloud_sdk_sanitization::{SecretString, try_append_secret_string};
use core::fmt;

/// Cleanup-owned, non-cloneable response text.
pub struct Text(SecretString);

impl Text {
    /// Inspect borrowed UTF-8 only for the lifetime of the callback.
    pub fn inspect<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        self.0
            .try_with_secret(f)
            .unwrap_or_else(|_| unreachable!("constructed from valid UTF-8"))
    }
    fn matches(&self, other: &str) -> bool {
        self.inspect(|s| s == other)
    }
    fn copy_from(s: &str) -> Result<Self, Error> {
        let mut text = SecretString::empty();
        try_append_secret_string(&mut text, s, 1_048_576).map_err(|_| Error::Limit)?;
        Ok(Self(text))
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Text([redacted])")
    }
}

pub(super) trait Parse: Sized {
    fn parse(value: &Value) -> Result<Self, Error>;
    fn field(value: &Value, key: &str) -> Result<Self, Error> {
        Self::parse(value.required(key)?)
    }
}

impl Parse for Text {
    fn parse(value: &Value) -> Result<Self, Error> {
        value.with_text(Self::copy_from)?
    }
}
impl Parse for u64 {
    fn parse(value: &Value) -> Result<Self, Error> {
        Ok(value.unsigned()?)
    }
}
impl Parse for u8 {
    fn parse(value: &Value) -> Result<Self, Error> {
        u8::try_from(value.unsigned()?).map_err(|_| Error::Schema)
    }
}
impl Parse for bool {
    fn parse(value: &Value) -> Result<Self, Error> {
        Ok(value.boolean()?)
    }
}
impl Parse for f64 {
    fn parse(value: &Value) -> Result<Self, Error> {
        value.with_number(|v| {
            v.parse::<Self>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or(Error::Schema)
        })?
    }
}

impl<T: Parse> Parse for Option<T> {
    fn parse(value: &Value) -> Result<Self, Error> {
        if value.kind() == Kind::Null {
            Ok(None)
        } else {
            T::parse(value).map(Some)
        }
    }
    fn field(value: &Value, key: &str) -> Result<Self, Error> {
        value
            .get(key)?
            .map(Self::parse)
            .transpose()
            .map(Option::flatten)
    }
}

impl<T: Parse> Parse for Field<T> {
    fn parse(value: &Value) -> Result<Self, Error> {
        if value.kind() == Kind::Null {
            Ok(Self::Null)
        } else {
            T::parse(value).map(Self::Value)
        }
    }
    fn field(value: &Value, key: &str) -> Result<Self, Error> {
        value.get(key)?.map_or(Ok(Self::Absent), Self::parse)
    }
}
impl<T: Parse> Parse for Vec<T> {
    fn parse(value: &Value) -> Result<Self, Error> {
        let items = value.array()?;
        let mut parsed = Self::new();
        parsed
            .try_reserve_exact(items.len())
            .map_err(|_| Error::Limit)?;
        for item in items {
            parsed.push(T::parse(item)?);
        }
        Ok(parsed)
    }
}

macro_rules! record {
    ($name:ident, $docs:literal, $($field:ident : $kind:ty => $wire:literal),+ $(,)?)=>{
        #[doc=$docs]
        pub struct $name{
            $(#[doc=concat!("Wire field `",$wire,"`.")] pub $field:$kind,)+
        }
        impl Parse for $name{
            fn parse(value:&Value)->Result<Self,Error>{
                if value.kind()!=Kind::Object {return Err(Error::Schema);}
                Ok(Self{$($field: <$kind>::field(value,$wire)?,)+})
            }
        }
        impl fmt::Debug for $name{
            fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
                f.write_str(concat!(stringify!($name),"([redacted])"))
            }
        }
    };
}

macro_rules! tag {
    ($name:ident,$doc:literal,$($variant:ident=>$text:literal),+$(,)?)=>{
        #[doc=$doc]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $name {$(#[doc=concat!("`",$text,"`.")] $variant,)+}
        impl Parse for $name{
            fn parse(value:&Value)->Result<Self,Error>{
                value.with_text(|s|match s{$($text=>Ok(Self::$variant),)+_=>Err(Error::Schema)})?
            }
        }
    };
}

mod batch;
mod events;
mod language;
mod page;
mod vectors;
pub use batch::*;
pub(super) use events::Protocol;
pub use events::*;
pub use language::*;
pub use page::*;
pub use vectors::*;

tag!(ListKind,"API list discriminator.",List=>"list");
tag!(ModelKind,"Model descriptor discriminator.",Model=>"model");
record!(Models,"Default-project model observations, not permission to run a model.",
    object:ListKind=>"object", data:Vec<Model> =>"data");
record!(Model,"One model from the discovery endpoint.",
    id:Text=>"id",object:ModelKind=>"object",created:Option<u64> =>"created",owned_by:Option<Text> =>"owned_by");

/// A typed result, decoded only after a checked HTTP 200 response.
#[derive(Debug)]
#[non_exhaustive]
// A fallible parser must not need an infallible heap allocation for a large result.
#[allow(clippy::large_enum_variant)]
pub enum Reply {
    /// Model discovery.
    Models(Models),
    /// Responses output.
    Response(ResponseResult),
    /// Chat completion.
    Chat(ChatResult),
    /// Embedding vectors.
    Embeddings(Embeddings),
    /// Ranked documents.
    Rankings(Rankings),
    /// Multipart transcription.
    Audio(Transcription),
    /// Batch returned by create, get, cancellation or deletion.
    Batch(Batch),
    /// One verified page. The caller decides whether to continue.
    Batches(BatchPage),
}

pub(super) fn decode(context: Context<'_>, bytes: &[u8]) -> Result<Reply, Error> {
    let value = json::decode(bytes, context.limits.response)?;
    if value.get("error")?.is_some_and(|e| e.kind() != Kind::Null) {
        return Err(Error::Response);
    }
    match context.request {
        Request::ChatStream(_) | Request::ResponseStream(_) | Request::AudioStream(_) => {
            Err(Error::Binding)
        }
        Request::ListModels => {
            let models = Models::parse(&value)?;
            for m in &models.data {
                m.id.inspect(super::input::model)?;
            }
            Ok(Reply::Models(models))
        }
        Request::Response(req) => language::response(&value, req).map(Reply::Response),
        Request::Chat(req) => language::chat(&value, req).map(Reply::Chat),
        Request::Embedding(req) => vectors::embeddings(&value, req).map(Reply::Embeddings),
        Request::Rerank(req) => vectors::rankings(&value, req).map(Reply::Rankings),
        Request::Audio(_) => batch::audio(&value).map(Reply::Audio),
        Request::CreateBatch(req) => batch::single(&value, Some(req), None).map(Reply::Batch),
        Request::GetBatch(id) | Request::CancelBatch(id) | Request::DeleteBatch(id) => {
            batch::single(&value, None, Some(id)).map(Reply::Batch)
        }
        Request::ListBatch(req) => {
            page::list(&value, context, req, bytes.len()).map(Reply::Batches)
        }
    }
}
