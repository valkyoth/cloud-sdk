use super::InferenceEndpoint;
use crate::cloud::shared::{CloudRequestError, encode_query};
use crate::labels::LabelSelector;
use crate::pagination::{Page, PerPage};
use crate::query::SourceQueryText;

/// Filters for a Console inference list. Encoding rejects fields not declared
/// by the selected operation, rather than silently dropping them.
#[derive(Clone, Copy, Default)]
pub struct InferenceListQuery<'a> {
    /// Exact name (except on token-scoped model lists).
    pub name: Option<SourceQueryText<'a>>,
    /// Project label selector, only for token lists.
    pub labels: Option<LabelSelector<'a>>,
    /// Token type filter, only for token lists.
    pub token_type: Option<SourceQueryText<'a>>,
    /// Ordered token sort terms: id, name or created, optionally with :asc or :desc.
    pub sort: &'a [&'a str],
    /// One-based page number.
    pub page: Option<Page>,
    /// Items per page (maximum 50).
    pub per_page: Option<PerPage>,
}

impl InferenceListQuery<'_> {
    /// Encode a bounded query without the leading question mark.
    pub fn write_query(
        self,
        endpoint: InferenceEndpoint,
        out: &mut [u8],
    ) -> Result<usize, CloudRequestError> {
        use InferenceEndpoint as E;
        if !matches!(
            endpoint,
            E::ListTokens | E::ListModels | E::ListTokenTypes | E::ListTokenModels(_)
        ) || (matches!(endpoint, E::ListTokenModels(_)) && self.name.is_some())
            || (endpoint != E::ListTokens
                && (self.labels.is_some() || self.token_type.is_some() || !self.sort.is_empty()))
            || self.page.is_some_and(|p| i64::try_from(p.get()).is_err())
            || self.per_page.is_some_and(|p| p.get() > 50)
            || self.sort.len() > 128
            || !self.sort.iter().all(|term| {
                matches!(
                    *term,
                    "id" | "id:asc"
                        | "id:desc"
                        | "name"
                        | "name:asc"
                        | "name:desc"
                        | "created"
                        | "created:asc"
                        | "created:desc"
                )
            })
        {
            return Err(CloudRequestError::InvalidType);
        }
        encode_query(out, |encoder, first| {
            if let Some(name) = self.name {
                encoder.query_pair(first, "name", name.as_str())?;
            }
            if let Some(labels) = self.labels {
                encoder.query_pair(first, "label_selector", labels.as_str())?;
            }
            if let Some(kind) = self.token_type {
                encoder.query_pair(first, "inference_token_type", kind.as_str())?;
            }
            for term in self.sort {
                encoder.query_pair(first, "sort", term)?;
            }
            if let Some(page) = self.page {
                encoder.query_u64(first, "page", page.get())?;
            }
            if let Some(per_page) = self.per_page {
                encoder.query_u64(first, "per_page", u64::from(per_page.get()))?;
            }
            Ok(())
        })
    }
}
