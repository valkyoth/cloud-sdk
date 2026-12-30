use super::*;

spelling!(Encoding,"Embedding elements on the wire.",Float=>"float",Base64=>"base64");

/// OpenaiApi supports strings, not arrays of tokenizer IDs.
#[derive(Clone, Copy)]
pub enum EmbeddingInput<'a> {
    /// One string.
    Text(&'a str),
    /// Up to 2048 strings.
    Many(&'a [&'a str]),
}

/// Embedding request bound to a reviewed model dimension profile.
#[derive(Clone, Copy)]
pub struct EmbeddingRequest<'a> {
    /// Embedding model ID.
    pub model: &'a str,
    /// Full dimensionality from the caller's trusted catalog.
    pub full_dimensions: u32,
    /// Whether this model supports reduced dimensions.
    pub matryoshka: bool,
    /// Requested number of output elements per vector.
    pub dimensions: Option<u32>,
    /// Input strings.
    pub input: EmbeddingInput<'a>,
    /// Omission requests floating point JSON numbers.
    pub encoding_format: Option<Encoding>,
}
impl EmbeddingRequest<'_> {
    pub(in crate::generative) fn encode(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        model(self.model)?;
        let dim = self.dimensions.unwrap_or(self.full_dimensions);
        if dim == 0
            || dim > self.full_dimensions
            || dim > 8192
            || (!self.matryoshka && dim != self.full_dimensions)
        {
            return Err(Error::Input);
        }
        object(w, |o| {
            o.put("model", self.model)?;
            let count = match self.input {
                EmbeddingInput::Text(s) if !s.is_empty() => {
                    o.put("input", s)?;
                    1
                }
                EmbeddingInput::Many(items)
                    if (1..=2048).contains(&items.len()) && items.iter().all(|s| !s.is_empty()) =>
                {
                    o.put("input", items)?;
                    items.len()
                }
                _ => return Err(Error::Input),
            };
            if self.encoding_format != Some(Encoding::Base64) {
                // Each row adds an object, index, kind and array. Reserve the envelope and usage.
                let values = usize::try_from(dim)
                    .ok()
                    .and_then(|d| d.checked_add(4))
                    .and_then(|d| d.checked_mul(count))
                    .and_then(|n| n.checked_add(16))
                    .ok_or(Error::Limit)?;
                if values > json::MAX_JSON_VALUES {
                    return Err(Error::Limit);
                }
            }
            o.optional("encoding_format", self.encoding_format)?;
            o.optional("dimensions", self.dimensions)
        })
    }
}

/// Rerank up to 1000 documents relative to a query.
#[derive(Clone, Copy)]
pub struct RerankRequest<'a> {
    /// Rerank model identifier.
    pub model: &'a str,
    /// Text of the query.
    pub query: &'a str,
    /// Candidate documents in their original index order.
    pub documents: &'a [&'a str],
    /// Number of results to return.
    pub top_n: Option<u32>,
}
impl RerankRequest<'_> {
    pub(in crate::generative) fn encode(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        model(self.model)?;
        if self.query.is_empty()
            || !(1..=1000).contains(&self.documents.len())
            || self.top_n.is_some_and(|n| {
                n == 0 || usize::try_from(n).map_or(true, |v| v > self.documents.len())
            })
        {
            return Err(Error::Input);
        }
        object(w, |o| {
            o.put("model", self.model)?;
            o.put("query", self.query)?;
            o.put("documents", self.documents)?;
            o.optional("top_n", self.top_n)
        })
    }
}
