use crate::association::ExpectedResponseIdentity;
use crate::inference::InferenceEndpoint;
use crate::prepared::operation::OperationClass;
use crate::prepared::{RequestShape, ResponseProfile, WireGroup};
use crate::request::ApiBaseUrl;
use cloud_sdk::operation::CostIntent;

impl InferenceEndpoint {
    pub(crate) const fn api_base_url(self) -> ApiBaseUrl {
        Self::BASE
    }
    pub(crate) const fn endpoint_group(self) -> WireGroup {
        WireGroup::Inference
    }
}

endpoint_wire!(
    InferenceEndpoint,
    endpoint => match endpoint {
        InferenceEndpoint::CreateToken | InferenceEndpoint::UpdateToken(_) => RequestShape::RequiredJson,
        InferenceEndpoint::ListModels | InferenceEndpoint::ListTokenTypes | InferenceEndpoint::ListTokens | InferenceEndpoint::ListTokenModels(_) => RequestShape::OptionalQuery,
        _ => RequestShape::None,
    },
    match endpoint {
        InferenceEndpoint::CreateToken => ResponseProfile::JsonCreated,
        InferenceEndpoint::DeleteToken(_) => ResponseProfile::NoContent,
        _ => ResponseProfile::JsonOk,
    },
    match endpoint {
        InferenceEndpoint::ListModels => "list_inference_models",
        InferenceEndpoint::GetModel(_) => "get_inference_model",
        InferenceEndpoint::ListTokenTypes => "list_inference_token_types",
        InferenceEndpoint::GetTokenType(_) => "get_inference_token_type",
        InferenceEndpoint::ListTokens => "list_inference_tokens",
        InferenceEndpoint::CreateToken => "create_inference_token",
        InferenceEndpoint::GetToken(_) => "get_inference_token",
        InferenceEndpoint::UpdateToken(_) => "update_inference_token",
        InferenceEndpoint::DeleteToken(_) => "delete_inference_token",
        InferenceEndpoint::ListTokenModels(_) => "list_inference_token_models",
    },
    match endpoint {
        InferenceEndpoint::CreateToken => OperationClass::NonIdempotentMutation,
        InferenceEndpoint::UpdateToken(_) => OperationClass::IdempotentCostUpdate,
        InferenceEndpoint::DeleteToken(_) => OperationClass::IdempotentDestructive,
        _ => OperationClass::ReadOnly,
    },
    match endpoint {
        InferenceEndpoint::CreateToken | InferenceEndpoint::UpdateToken(_) => CostIntent::MayIncurCost,
        _ => CostIntent::NoKnownCost,
    },
    identity endpoint => match endpoint {
        InferenceEndpoint::GetToken(id) | InferenceEndpoint::UpdateToken(id) | InferenceEndpoint::GetTokenType(id) | InferenceEndpoint::GetModel(id) => ExpectedResponseIdentity::InferenceResource(id.get()),
        InferenceEndpoint::ListTokenModels(id) => ExpectedResponseIdentity::InferenceTokenModels(id.get()),
        _ => ExpectedResponseIdentity::None,
    }
);
