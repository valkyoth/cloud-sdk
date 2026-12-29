//! Endpoint and existing request adapters.

use cloud_sdk::Method;
use cloud_sdk::operation::{CostIntent, PreparationStorage, PrepareOperation, PreparedRequest};

use crate::actions::{ActionEndpoint, ActionListRequest};
use crate::cloud::catalog::{
    CatalogGetEndpoint, CatalogListEndpoint, CatalogListRequest, CatalogSingletonEndpoint,
};
use crate::{EndpointGroup, request::ApiBaseUrl};

use super::operation::{OperationClass, operation_metadata};
use super::{HetznerPreparationError, HetznerPreparedOperation, RequestShape, ResponseProfile};

impl crate::prepared::EndpointWire for ActionEndpoint {
    fn method(self) -> Method {
        self.method()
    }

    fn api_base_url(self) -> ApiBaseUrl {
        self.api_base_url()
    }

    fn endpoint_group(self) -> crate::prepared::WireGroup {
        self.endpoint_group().into()
    }

    fn write_path(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        self.write_path(output)
            .map_err(|_| HetznerPreparationError::Path)
    }

    fn request_shape(self) -> RequestShape {
        match self {
            Self::List => RequestShape::RequiredQuery,
            Self::Get(_) => RequestShape::None,
        }
    }

    fn response_profile(self) -> ResponseProfile {
        ResponseProfile::JsonOk
    }

    fn metadata(self) -> Result<cloud_sdk::operation::OperationMetadata, HetznerPreparationError> {
        operation_metadata(OperationClass::ReadOnly, CostIntent::NoKnownCost)
    }

    fn operation_key(self) -> &'static str {
        match self {
            Self::List => "get_actions",
            Self::Get(_) => "get_action",
        }
    }

    fn expected_response_identity(self) -> crate::association::ExpectedResponseIdentity {
        let _ = self;
        crate::association::ExpectedResponseIdentity::None
    }
}

impl crate::prepared::QueryWire for ActionListRequest<'_> {
    fn write_query(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        self.write_query(output)
            .map_err(|_| HetznerPreparationError::Query)
    }

    fn operation_key(self) -> &'static str {
        "get_actions"
    }
}

impl PrepareOperation for ActionEndpoint {
    type Error = HetznerPreparationError;

    fn prepare<'storage>(
        &self,
        storage: PreparationStorage<'storage>,
    ) -> Result<PreparedRequest<'storage>, Self::Error> {
        HetznerPreparedOperation::endpoint(*self).prepare(storage)
    }
}

impl PrepareOperation for ActionListRequest<'_> {
    type Error = HetznerPreparationError;

    fn prepare<'storage>(
        &self,
        storage: PreparationStorage<'storage>,
    ) -> Result<PreparedRequest<'storage>, Self::Error> {
        HetznerPreparedOperation::query(self.endpoint(), *self).prepare(storage)
    }
}

impl crate::prepared::EndpointWire for CatalogListEndpoint {
    fn method(self) -> Method {
        Method::Get
    }

    fn api_base_url(self) -> ApiBaseUrl {
        ApiBaseUrl::CloudV1
    }

    fn endpoint_group(self) -> crate::prepared::WireGroup {
        match self {
            Self::Locations => EndpointGroup::Locations,
            Self::ServerTypes => EndpointGroup::ServerTypes,
            Self::LoadBalancerTypes => EndpointGroup::LoadBalancerTypes,
            Self::Isos => EndpointGroup::Isos,
            Self::PublicImages(_) => EndpointGroup::Images,
        }
        .into()
    }

    fn write_path(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        let path = self.path().map_err(|_| HetznerPreparationError::Path)?;
        write_catalog_path(output, path.as_str())
    }

    fn write_scoped_query(
        self,
        query: impl crate::prepared::QueryWire,
        output: &mut [u8],
    ) -> Result<usize, HetznerPreparationError> {
        let mut len = query.write_query(output)?;
        let Self::PublicImages(kind) = self else {
            return Ok(len);
        };
        // All sealed query writers escape delimiters and emit literal enum values.
        let mut types = output
            .get(..len)
            .ok_or(HetznerPreparationError::Query)?
            .split(|byte| *byte == b'&')
            .filter_map(|pair| pair.strip_prefix(b"type="));
        if let Some(value) = types.next() {
            if value != kind.as_api_str().as_bytes() || types.next().is_some() {
                return Err(HetznerPreparationError::OperationMismatch);
            }
        } else {
            let mut first = len == 0;
            cloud_sdk::buffer::write_query_pair(
                output,
                &mut len,
                &mut first,
                "type",
                kind.as_api_str(),
                HetznerPreparationError::Query,
            )?;
        }
        Ok(len)
    }

    fn request_shape(self) -> RequestShape {
        RequestShape::OptionalQuery
    }

    fn response_profile(self) -> ResponseProfile {
        ResponseProfile::JsonOk
    }

    fn metadata(self) -> Result<cloud_sdk::operation::OperationMetadata, HetznerPreparationError> {
        operation_metadata(OperationClass::ReadOnly, CostIntent::NoKnownCost)
    }

    fn operation_key(self) -> &'static str {
        match self {
            Self::Locations => "list_locations",
            Self::ServerTypes => "list_server_types",
            Self::LoadBalancerTypes => "list_load_balancer_types",
            Self::Isos => "list_isos",
            Self::PublicImages(_) => "list_images",
        }
    }

    fn expected_response_identity(self) -> crate::association::ExpectedResponseIdentity {
        let _ = self;
        crate::association::ExpectedResponseIdentity::None
    }
}

impl crate::prepared::EndpointWire for CatalogGetEndpoint {
    fn method(self) -> Method {
        Method::Get
    }

    fn api_base_url(self) -> ApiBaseUrl {
        ApiBaseUrl::CloudV1
    }

    fn endpoint_group(self) -> crate::prepared::WireGroup {
        match self {
            Self::Location(_) => EndpointGroup::Locations,
            Self::ServerType(_) => EndpointGroup::ServerTypes,
            Self::LoadBalancerType(_) => EndpointGroup::LoadBalancerTypes,
            Self::Iso(_) => EndpointGroup::Isos,
            Self::PublicImage(_) => EndpointGroup::Images,
        }
        .into()
    }

    fn write_path(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        self.write_path(output)
            .map_err(|_| HetznerPreparationError::Path)
    }

    fn request_shape(self) -> RequestShape {
        RequestShape::None
    }

    fn response_profile(self) -> ResponseProfile {
        ResponseProfile::JsonOk
    }

    fn metadata(self) -> Result<cloud_sdk::operation::OperationMetadata, HetznerPreparationError> {
        operation_metadata(OperationClass::ReadOnly, CostIntent::NoKnownCost)
    }

    fn operation_key(self) -> &'static str {
        match self {
            Self::Location(_) => "get_location",
            Self::ServerType(_) => "get_server_type",
            Self::LoadBalancerType(_) => "get_load_balancer_type",
            Self::Iso(_) => "get_iso",
            Self::PublicImage(_) => "get_image",
        }
    }

    fn expected_response_identity(self) -> crate::association::ExpectedResponseIdentity {
        let _ = self;
        crate::association::ExpectedResponseIdentity::None
    }
}

impl crate::prepared::EndpointWire for CatalogSingletonEndpoint {
    fn method(self) -> Method {
        Method::Get
    }

    fn api_base_url(self) -> ApiBaseUrl {
        ApiBaseUrl::CloudV1
    }

    fn endpoint_group(self) -> crate::prepared::WireGroup {
        EndpointGroup::Pricing.into()
    }

    fn write_path(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        let path = self.path().map_err(|_| HetznerPreparationError::Path)?;
        write_catalog_path(output, path.as_str())
    }

    fn request_shape(self) -> RequestShape {
        RequestShape::None
    }

    fn response_profile(self) -> ResponseProfile {
        ResponseProfile::JsonOk
    }

    fn metadata(self) -> Result<cloud_sdk::operation::OperationMetadata, HetznerPreparationError> {
        operation_metadata(OperationClass::ReadOnly, CostIntent::NoKnownCost)
    }

    fn operation_key(self) -> &'static str {
        "get_pricing"
    }

    fn expected_response_identity(self) -> crate::association::ExpectedResponseIdentity {
        let _ = self;
        crate::association::ExpectedResponseIdentity::None
    }
}

impl crate::prepared::QueryWire for CatalogListRequest<'_> {
    fn write_query(self, output: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        self.write_query(output)
            .map_err(|_| HetznerPreparationError::Query)
    }

    fn operation_key(self) -> &'static str {
        crate::prepared::EndpointWire::operation_key(self.endpoint())
    }
}

macro_rules! impl_endpoint_prepare {
    ($($type:ty),+ $(,)?) => {$ (
        impl PrepareOperation for $type {
            type Error = HetznerPreparationError;

            fn prepare<'storage>(
                &self,
                storage: PreparationStorage<'storage>,
            ) -> Result<PreparedRequest<'storage>, Self::Error> {
                HetznerPreparedOperation::endpoint(*self).prepare(storage)
            }
        }
    )+ };
}

impl_endpoint_prepare!(
    CatalogListEndpoint,
    CatalogGetEndpoint,
    CatalogSingletonEndpoint
);

impl PrepareOperation for CatalogListRequest<'_> {
    type Error = HetznerPreparationError;

    fn prepare<'storage>(
        &self,
        storage: PreparationStorage<'storage>,
    ) -> Result<PreparedRequest<'storage>, Self::Error> {
        HetznerPreparedOperation::query(self.endpoint(), *self).prepare(storage)
    }
}

fn write_catalog_path(output: &mut [u8], path: &str) -> Result<usize, HetznerPreparationError> {
    let target = output
        .get_mut(..path.len())
        .ok_or(HetznerPreparationError::Path)?;
    target.copy_from_slice(path.as_bytes());
    Ok(path.len())
}

macro_rules! endpoint_wire {
    (@identity $endpoint:expr, $value:ident => $identity:expr) => {{
        let $value = $endpoint;
        $identity
    }};
    (
        $type:ty,
        $value:ident => $shape:expr,
        $response:expr,
        match $key_value:ident {
            $($key_pattern:pat => $key:literal),+ $(,)?
        },
        $class:expr,
        $cost:expr
        , identity $identity_value:ident => $identity:expr
        $(,)?
    ) => {
        impl crate::prepared::EndpointWire for $type {
            fn method(self) -> cloud_sdk::Method {
                <$type>::method(self)
            }

            fn api_base_url(self) -> crate::request::ApiBaseUrl {
                <$type>::api_base_url(self)
            }

            fn endpoint_group(self) -> crate::prepared::WireGroup {
                <$type>::endpoint_group(self).into()
            }

            fn write_path(
                self,
                output: &mut [u8],
            ) -> Result<usize, super::HetznerPreparationError> {
                <$type>::write_path(self, output).map_err(|_| super::HetznerPreparationError::Path)
            }

            fn request_shape(self) -> super::RequestShape {
                let $value = self;
                let _ = $value;
                $shape
            }

            fn response_profile(self) -> super::ResponseProfile {
                let $value = self;
                let _ = $value;
                $response
            }

            fn metadata(
                self,
            ) -> Result<cloud_sdk::operation::OperationMetadata, super::HetznerPreparationError>
            {
                let $value = self;
                let _ = $value;
                crate::prepared::operation::operation_metadata($class, $cost)
            }

            fn operation_key(self) -> &'static str {
                let $key_value = self;
                match $key_value {
                    $($key_pattern => $key),+
                }
            }

            fn expected_response_identity(
                self,
            ) -> crate::association::ExpectedResponseIdentity {
                endpoint_wire!(@identity self, $identity_value => $identity)
            }
        }

        impl cloud_sdk::operation::PrepareOperation for $type {
            type Error = super::HetznerPreparationError;

            fn prepare<'storage>(
                &self,
                storage: cloud_sdk::operation::PreparationStorage<'storage>,
            ) -> Result<cloud_sdk::operation::PreparedRequest<'storage>, Self::Error> {
                super::HetznerPreparedOperation::endpoint(*self).prepare(storage)
            }
        }
    };
}

macro_rules! query_wire {
    ($type:ty, $value:ident => $endpoint:expr) => {
        impl crate::prepared::QueryWire for $type {
            fn write_query(
                self,
                output: &mut [u8],
            ) -> Result<usize, super::HetznerPreparationError> {
                <$type>::write_query(self, output)
                    .map_err(|_| super::HetznerPreparationError::Query)
            }

            fn operation_key(self) -> &'static str {
                let $value = self;
                crate::prepared::EndpointWire::operation_key($endpoint)
            }
        }

        impl cloud_sdk::operation::PrepareOperation for $type {
            type Error = super::HetznerPreparationError;

            fn prepare<'storage>(
                &self,
                storage: cloud_sdk::operation::PreparationStorage<'storage>,
            ) -> Result<cloud_sdk::operation::PreparedRequest<'storage>, Self::Error> {
                let $value = *self;
                super::HetznerPreparedOperation::query($endpoint, *self).prepare(storage)
            }
        }
    };
}

impl crate::prepared::QueryWire for crate::query::SourceLockedQuery<'_> {
    fn write_query(self, output: &mut [u8]) -> Result<usize, super::HetznerPreparationError> {
        self.write_query(output)
            .map_err(|_| super::HetznerPreparationError::Query)
    }

    fn operation_key(self) -> &'static str {
        self.operation_id()
    }
}

mod compute;
mod inference;
mod network;
mod network_members;
mod security_dns;
mod storage;
