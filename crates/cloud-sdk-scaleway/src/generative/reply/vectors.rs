use super::*;
use crate::generative::{EmbeddingInput, EmbeddingRequest, Encoding, RerankRequest};
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};

tag!(EmbeddingKind,"Vector object discriminator.", Embedding=>"embedding");
record!(EmbeddingUsage,"Embedding accounting.",
    prompt_tokens:u64=>"prompt_tokens",total_tokens:u64=>"total_tokens",completion_tokens:Option<u64> =>"completion_tokens");
record!(RankingUsage,"Reranking accounting.",total_tokens:u64=>"total_tokens");
record!(Document,"Optional returned ranking input.",text:Text=>"text");
record!(Ranking,"A relevance observation for one original document.",
    index:u64=>"index",relevance_score:f64=>"relevance_score",document:Option<Document> =>"document");
record!(Rankings,"Ranked results. An index is never an instruction to fetch additional data.",
    id:Option<u64> =>"id",model:Text=>"model",results:Vec<Ranking> =>"results",usage:Option<RankingUsage> =>"usage");
record!(Embedding,"A single protected embedding.",
    index:u64=>"index",object:EmbeddingKind=>"object",embedding:Vector=>"embedding");
record!(Embeddings,"A checked vector per original input.",
    id:Option<u64> =>"id",object:ListKind=>"object",created:Option<u64> =>"created",
    model:Text=>"model",data:Vec<Embedding> =>"data",usage:Option<EmbeddingUsage> =>"usage");

/// Cleanup-owned float32 coordinates. Access does not allocate another vector.
pub struct Vector {
    encoding: Encoding,
    storage: SecretBoxBytes,
    dimensions: usize,
}

impl Vector {
    /// Number of finite coordinates.
    #[must_use]
    pub const fn dimensions(&self) -> usize {
        self.dimensions
    }
    /// Read one coordinate in source order.
    #[must_use]
    pub fn coordinate(&self, index: usize) -> Option<f32> {
        let start = index.checked_mul(4)?;
        let end = start.checked_add(4)?;
        self.storage
            .with_secret(|bytes| Some(f32::from_le_bytes(bytes.get(start..end)?.try_into().ok()?)))
    }
}

impl Parse for Vector {
    fn parse(value: &Value) -> Result<Self, Error> {
        let (encoding, len) = match value.kind() {
            Kind::Array => (
                Encoding::Float,
                value.array()?.len().checked_mul(4).ok_or(Error::Limit)?,
            ),
            Kind::Text => (Encoding::Base64, value.with_text(str::len)?),
            _ => return Err(Error::Schema),
        };
        if len == 0 || len > 43_692 {
            return Err(Error::Limit);
        }
        let mut buffer = Vec::new();
        buffer.try_reserve_exact(len).map_err(|_| Error::Limit)?;
        buffer.resize(len, 0);
        let mut guarded = SecretBuffer::new(&mut buffer);
        let used = match encoding {
            Encoding::Float => {
                for (bytes, num) in guarded
                    .as_mut_slice()
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(value.array()?)
                {
                    let coordinate = num
                        .with_number(|v| v.parse::<f32>())?
                        .map_err(|_| Error::Schema)?;
                    bytes.copy_from_slice(&coordinate.to_le_bytes());
                }
                len
            }
            Encoding::Base64 => value
                .with_text(|s| {
                    base64_ng::STANDARD.decode_slice(s.as_bytes(), guarded.as_mut_slice())
                })?
                .map_err(|_| Error::Schema)?,
        };
        if used == 0 || !used.is_multiple_of(4) {
            return Err(Error::Schema);
        }
        let bytes = guarded.as_slice().get(..used).ok_or(Error::Schema)?;
        for chunk in bytes.as_chunks::<4>().0 {
            if !f32::from_le_bytes(*chunk).is_finite() {
                return Err(Error::Schema);
            }
        }
        let storage = SecretBoxBytes::try_from_slice(bytes, 32_768).map_err(|_| Error::Limit)?;
        Ok(Self {
            encoding,
            storage,
            dimensions: used.checked_div(4).ok_or(Error::Schema)?,
        })
    }
}

pub(super) fn embeddings(value: &Value, req: &EmbeddingRequest<'_>) -> Result<Embeddings, Error> {
    let list = Embeddings::parse(value)?;
    let count = match req.input {
        EmbeddingInput::Text(_) => 1,
        EmbeddingInput::Many(items) => items.len(),
    };
    let dim =
        usize::try_from(req.dimensions.unwrap_or(req.full_dimensions)).map_err(|_| Error::Limit)?;
    if !list.model.matches(req.model) || list.data.len() != count {
        return Err(Error::Schema);
    }
    let mut seen = [false; 2048];
    for entry in &list.data {
        let index = usize::try_from(entry.index).map_err(|_| Error::Schema)?;
        if index >= count
            || core::mem::replace(seen.get_mut(index).ok_or(Error::Schema)?, true)
            || entry.embedding.dimensions != dim
            || entry.embedding.encoding != req.encoding_format.unwrap_or(Encoding::Float)
        {
            return Err(Error::Schema);
        }
    }
    if let Some(usage) = &list.usage
        && usage
            .prompt_tokens
            .checked_add(usage.completion_tokens.unwrap_or(0))
            != Some(usage.total_tokens)
    {
        return Err(Error::Schema);
    }
    Ok(list)
}

pub(super) fn rankings(value: &Value, req: &RerankRequest<'_>) -> Result<Rankings, Error> {
    let list = Rankings::parse(value)?;
    let max = req
        .top_n
        .map(usize::try_from)
        .transpose()
        .map_err(|_| Error::Limit)?
        .unwrap_or(req.documents.len());
    if !list.model.matches(req.model) || list.results.is_empty() || list.results.len() > max {
        return Err(Error::Schema);
    }
    let mut seen = [false; 1000];
    for entry in &list.results {
        let index = usize::try_from(entry.index).map_err(|_| Error::Schema)?;
        let original = req.documents.get(index).ok_or(Error::Schema)?;
        if core::mem::replace(seen.get_mut(index).ok_or(Error::Schema)?, true)
            || entry
                .document
                .as_ref()
                .is_some_and(|d| !d.text.matches(original))
        {
            return Err(Error::Schema);
        }
    }
    Ok(list)
}
