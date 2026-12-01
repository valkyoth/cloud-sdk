//! Console API for managing inference models, token types, and inference tokens.
//! These operations do not submit prompts or execute models.
//!
//! Prepare a model lookup by name without credentials or network access:
//! ```rust
//! use cloud_sdk_hetzner::association::{AssociatedOperation, operations::ListInferenceModels};
//! use cloud_sdk_hetzner::inference::{InferenceEndpoint, InferenceListQuery};
//! use cloud_sdk_hetzner::query::SourceQueryText;
//!
//! let endpoint = InferenceEndpoint::ListModels;
//! let filters = InferenceListQuery {
//!     name: Some(SourceQueryText::new("Qwen/Qwen3.8-27B")?),
//!     ..Default::default()
//! };
//! let operation = AssociatedOperation::<ListInferenceModels, _, _>::query(
//!     endpoint, filters.bind(endpoint)?,
//! )?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod body;
mod query;
pub use body::{CostCap, CreateToken, TokenName, UpdateToken};
pub use query::{BoundInferenceQuery, InferenceListQuery};

use crate::cloud::shared::{CloudRequestError, CloudResourceId, write_id_path, write_static_path};
use crate::request::ApiBaseUrl;
use cloud_sdk::Method;

/// One operation on the official Console v1 management endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InferenceEndpoint {
    /// Enumerate inference models.
    ListModels,
    /// Inspect a model.
    GetModel(CloudResourceId),
    /// Enumerate inference token types.
    ListTokenTypes,
    /// Inspect a token type.
    GetTokenType(CloudResourceId),
    /// Enumerate the project's tokens.
    ListTokens,
    /// Provision a token. The result contains a one-time credential.
    CreateToken,
    /// Inspect token metadata, not the credential.
    GetToken(CloudResourceId),
    /// Change token metadata or its monthly spending limit.
    UpdateToken(CloudResourceId),
    /// Revoke a token.
    DeleteToken(CloudResourceId),
    /// Enumerate models accessible with the identified token.
    ListTokenModels(CloudResourceId),
}

impl InferenceEndpoint {
    /// Official management origin (not the model inference origin).
    pub const BASE: ApiBaseUrl = ApiBaseUrl::HetznerV1;

    /// HTTP method from the management specification.
    #[must_use]
    pub const fn method(self) -> Method {
        match self {
            Self::CreateToken => Method::Post,
            Self::UpdateToken(_) => Method::Put,
            Self::DeleteToken(_) => Method::Delete,
            _ => Method::Get,
        }
    }

    /// Encode the relative path atomically in caller-owned storage.
    pub fn write_path(self, out: &mut [u8]) -> Result<usize, CloudRequestError> {
        match self {
            Self::ListModels => write_static_path(out, "/inference_models"),
            Self::GetModel(id) => write_id_path(out, "/inference_models/", id, ""),
            Self::ListTokenTypes => write_static_path(out, "/inference_token_types"),
            Self::GetTokenType(id) => write_id_path(out, "/inference_token_types/", id, ""),
            Self::ListTokens | Self::CreateToken => write_static_path(out, "/inference_tokens"),
            Self::GetToken(id) | Self::UpdateToken(id) | Self::DeleteToken(id) => {
                write_id_path(out, "/inference_tokens/", id, "")
            }
            Self::ListTokenModels(id) => write_id_path(out, "/inference_tokens/", id, "/models"),
        }
    }
}

#[cfg(test)]
mod tests;
