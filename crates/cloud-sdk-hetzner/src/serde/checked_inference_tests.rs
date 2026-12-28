use cloud_sdk::operation::PreparationStorage;
use cloud_sdk::transport::StatusCode;

use super::checked_fixtures::resource_value;
use super::checked_test_support::{decode_typed_checked_response, response};
use super::{HetznerDecodeError, HetznerSuccess, ResponseModelError};
use crate::association::{AssociatedOperation, operations};
use crate::cloud::shared::{CloudResourceId, CloudText};
use crate::inference::{CreateToken, InferenceEndpoint, TokenName};

#[test]
fn token_mutations_require_the_reviewed_permit_and_never_retry() {
    use crate::association::{HetznerOperation, PermitClass, RetryPolicy};
    for (descriptor, permit) in [
        (
            operations::CreateInferenceToken::DESCRIPTOR,
            PermitClass::Cost,
        ),
        (
            operations::UpdateInferenceToken::DESCRIPTOR,
            PermitClass::Cost,
        ),
        (
            operations::DeleteInferenceToken::DESCRIPTOR,
            PermitClass::Destructive,
        ),
    ] {
        assert_eq!(descriptor.permit(), permit);
        assert_eq!(descriptor.retry(), RetryPolicy::Never);
        assert_eq!(descriptor.service_id(), crate::INFERENCE_SERVICE_ID);
        assert_eq!(descriptor.api_base_url(), InferenceEndpoint::BASE);
    }
}

#[test]
fn get_token_rejects_another_resource() -> Result<(), alloc::boxed::Box<dyn core::error::Error>> {
    let id = CloudResourceId::new(1).ok_or(ResponseModelError::InvalidIdentifier)?;
    let op = AssociatedOperation::<operations::GetInferenceToken, _>::endpoint(
        InferenceEndpoint::GetToken(id),
    )?;
    for returned in [1, 2] {
        let mut token = resource_value("inference_token");
        let Some(object) = token.as_object_mut() else {
            unreachable!("expected token fixture")
        };
        object.insert("id".into(), serde_json::json!(returned));
        let payload = serde_json::to_vec(&serde_json::json!({"inference_token":token}))?;
        let mut target = [0; 128];
        let mut body = [];
        let prepared = op.prepare_typed(PreparationStorage::new(&mut target, &mut body))?;
        let decoded = decode_typed_checked_response(prepared, response(StatusCode::OK, &payload));
        if returned == 1 {
            assert!(decoded.is_ok());
        } else {
            assert!(matches!(
                decoded,
                Err(HetznerDecodeError::Model(
                    ResponseModelError::ResponseIdentityMismatch
                ))
            ));
        }
    }
    Ok(())
}

#[test]
fn create_requires_a_protected_one_time_key()
-> Result<(), alloc::boxed::Box<dyn core::error::Error>> {
    let token = CreateToken {
        name: TokenName::new("example")?,
        token_type: CloudText::new("usgb")?,
        cost_cap: None,
        labels: None,
    };
    let operation = AssociatedOperation::<operations::CreateInferenceToken, _, _, _>::json(
        InferenceEndpoint::CreateToken,
        token,
    )?;
    let value = resource_value("inference_token");
    for (key, valid) in [
        (serde_json::json!("fixture-only"), true),
        (serde_json::Value::Null, false),
        (serde_json::json!(42), false),
    ] {
        let payload = serde_json::to_vec(&serde_json::json!({"inference_token":value,"key":key}))?;
        let mut target = [0; 128];
        let mut body = [0; 128];
        let prepared = operation.prepare_typed(PreparationStorage::new(&mut target, &mut body))?;
        let result =
            decode_typed_checked_response(prepared, response(StatusCode::CREATED, &payload));
        if valid {
            let success = result?.into_success();
            assert!(!alloc::format!("{success:?}").contains("fixture-only"));
            let HetznerSuccess::Composite(composite) = success else {
                unreachable!("expected created token")
            };
            let Some(Some(secret)) = composite.secret("key") else {
                unreachable!("missing token key")
            };
            assert!(secret.try_with_secret(|text| text == "fixture-only")?);
        } else {
            assert!(matches!(result, Err(HetznerDecodeError::Model(_))));
        }
    }
    Ok(())
}

#[test]
fn scoped_model_page_rejects_another_token() -> Result<(), alloc::boxed::Box<dyn core::error::Error>>
{
    let id = CloudResourceId::new(1).ok_or(ResponseModelError::InvalidIdentifier)?;
    let operation = AssociatedOperation::<operations::ListInferenceTokenModels, _>::endpoint(
        InferenceEndpoint::ListTokenModels(id),
    )?;
    for parent in [1, 2] {
        let mut model = resource_value("models");
        let Some(object) = model.as_object_mut() else {
            unreachable!("expected model fixture")
        };
        object.insert("inference_token".into(), serde_json::json!(parent));
        let meta: serde_json::Value = serde_json::from_str(super::checked_tests::pagination())?;
        let payload = serde_json::to_vec(&serde_json::json!({"models":[model],"meta":meta}))?;
        let mut target = [0; 128];
        let mut body = [];
        let prepared = operation.prepare_typed(PreparationStorage::new(&mut target, &mut body))?;
        let decoded = decode_typed_checked_response(prepared, response(StatusCode::OK, &payload));
        if parent == 1 {
            assert!(decoded.is_ok());
        } else {
            assert!(matches!(
                decoded,
                Err(HetznerDecodeError::Model(
                    ResponseModelError::ResponseIdentityMismatch
                ))
            ));
        }
    }
    Ok(())
}
