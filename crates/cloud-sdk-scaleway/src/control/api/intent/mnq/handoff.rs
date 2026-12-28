use super::super::super::mnq::v1beta1::{sns, sqs};
use super::*;
use crate::credentials::{AccessKeyPair, CredentialError, Credentials, MAX_SECRET_KEY_BYTES};
use cloud_sdk::authentication::{
    CredentialLifetime, CredentialTimestamp, MAX_SIGNING_KEY_ID_BYTES,
};
use cloud_sdk_sanitization::SecretBoxBytes;

fn credential_error(error: CredentialError) -> ContractError {
    match error {
        CredentialError::Allocation => ContractError::Allocation,
        CredentialError::TooLong => ContractError::Limit,
        CredentialError::Scope(_) => ContractError::Scope,
        _ => ContractError::Value,
    }
}

macro_rules! handoff {
    ($operation:ty, $response:ty, $permissions:ty, $service:ident) => {
        impl ControlResponse<$operation> {
            /// Consume this creation result as protected signing material for
            /// the exact product, project and region. No returned URL is used.
            ///
            /// Supply the trusted project and region again, an audience buffer of
            /// `cloud_sdk::authentication::MAX_SCOPE_VALUE_BYTES` and your chosen
            /// local expiration policy. Store the credential ID before consumption
            /// for later revocation. A failed conversion also drops the result.
            pub fn into_messaging_credentials<'a>(
                self,
                project: ProjectId<'a>,
                region: Region,
                audience: &'a mut [u8],
                lifetime: Option<CredentialLifetime>,
                now: CredentialTimestamp,
            ) -> Result<(Credentials<'a, AccessKeyPair>, MessagingPermissions)> {
                let item = self.data()?;
                if !item
                    .get(<$response>::PROJECT_ID)?
                    .required()?
                    .inspect(|v| v == project.as_str())?
                    || !item
                        .get(<$response>::REGION)?
                        .required()?
                        .inspect(|v| v == region.as_str())?
                {
                    return Err(ContractError::Scope);
                }
                let destination = MessagingProtocol::$service.destination(project, region)?;
                let scope = destination
                    .authentication(audience)
                    .map_err(|_| ContractError::Limit)?
                    .credential_scope()
                    .map_err(credential_error)?;
                let flags = item.get(<$response>::PERMISSIONS)?.required()?;
                let permissions = MessagingPermissions {
                    can_publish: flags.get(<$permissions>::CAN_PUBLISH)?.required()?,
                    can_receive: flags.get(<$permissions>::CAN_RECEIVE)?.required()?,
                    can_manage: flags.get(<$permissions>::CAN_MANAGE)?.required()?,
                };
                let access = item
                    .get(<$response>::ACCESS_KEY)?
                    .required()?
                    .inspect(|key| {
                        SecretBoxBytes::try_from_slice(key.as_bytes(), MAX_SIGNING_KEY_ID_BYTES)
                    })?
                    .map_err(|_| ContractError::Allocation)?;
                let secret = item
                    .get(<$response>::SECRET_KEY)?
                    .required()?
                    .inspect(|key| {
                        SecretBoxBytes::try_from_slice(key.as_bytes(), MAX_SECRET_KEY_BYTES)
                    })?
                    .map_err(|_| ContractError::Allocation)?;
                let pair =
                    AccessKeyPair::from_protected(access, secret).map_err(credential_error)?;
                let owner =
                    Credentials::new(scope, pair, lifetime, now).map_err(credential_error)?;
                Ok((owner, permissions))
            }
        }
    };
}

handoff!(
    sqs::CreateSqsCredentials,
    sqs::SqsCredentials,
    sqs::SqsPermissions,
    Sqs
);
handoff!(
    sns::CreateSnsCredentials,
    sns::SnsCredentials,
    sns::SnsPermissions,
    Sns
);
