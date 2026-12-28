#![no_std]
#![doc = include_str!("../README.md")]
#![allow(
    clippy::match_like_matches_macro,
    reason = "prepared evidence forbids expression macros to prevent resolution confusion"
)]

#[cfg(feature = "std")]
extern crate std;

#[cfg(any(feature = "alloc", test))]
extern crate alloc;

macro_rules! impl_static_error {
    ($error:ty, $($pattern:pat => $message:literal),+ $(,)?) => {
        impl core::fmt::Display for $error {
            fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                formatter.write_str(match self {
                    $($pattern => $message,)+
                })
            }
        }

        impl core::error::Error for $error {}
    };
}

pub mod actions;
pub mod association;
pub mod client;
pub mod cloud;
mod display;
pub mod dns;
pub mod endpoint;
pub mod identity;
pub mod inference;
pub mod labels;
pub mod metadata;
pub mod pagination;
pub mod prepared;
pub mod query;
pub mod rate_limit;
pub mod request;
pub mod response;
pub mod robot;
pub mod security;
#[cfg(feature = "serde")]
pub mod serde;
pub mod storage;

pub use endpoint::{
    ApiSurface, EndpointGroup, OfficialEndpointError, ROBOT_API_BASE_URL, official_endpoint_policy,
    official_robot_endpoint_policy, verify_any_official_endpoint, verify_official_endpoint,
    verify_official_robot_endpoint,
};
pub use identity::{
    CLOUD_SERVICE_ID, CloudService, DNS_SERVICE_ID, DnsService, HETZNER_PROVIDER_ID, Hetzner,
    INFERENCE_SERVICE_ID, InferenceService, ROBOT_SERVICE_ID, RobotService, SECURITY_SERVICE_ID,
    STORAGE_SERVICE_ID, SecurityService, StorageService,
};
pub use request::{CLOUD_API_BASE_URL, CLOUD_API_VERSION};

#[cfg(test)]
mod tests {
    use super::{ApiSurface, EndpointGroup, OfficialEndpointError};
    use crate::actions::ActionRequestError;
    use crate::cloud::catalog::CatalogRequestError;
    use crate::cloud::firewalls::rules::FirewallRuleError;
    use crate::cloud::ip::IpValidationError;
    use crate::cloud::load_balancers::LoadBalancerRequestError;
    use crate::cloud::servers::ServerRequestError;
    use crate::cloud::shared::CloudRequestError;
    use crate::dns::rrsets::RrsetRequestError;
    use crate::dns::zones::ZoneRequestError;
    use crate::labels::LabelError;
    use crate::pagination::{PaginationError, SortError};
    use crate::query::{QueryError, SourceQueryError};
    use crate::rate_limit::HetznerQuotaError;
    use crate::request::EndpointPathError;
    use crate::response::ApiError;
    use crate::robot::RobotFormError;
    #[cfg(feature = "serde")]
    use crate::robot::{RobotCancellationDecodeError, RobotDecodeError};
    #[cfg(feature = "alloc")]
    use crate::robot::{
        RobotCancellationRequestError, RobotCancellationValueError, RobotCredentialError,
        RobotCredentialRotationError, RobotCredentialStateError,
    };
    use crate::security::ssh_keys::SecurityRequestError;
    #[cfg(feature = "serde")]
    use crate::serde::{ApiErrorResponse, ResponseSizeError, RrsetBodyError};
    use core::fmt::{self, Write};

    #[test]
    fn sdk_exposes_endpoint_domains() {
        assert_eq!(EndpointGroup::Firewalls.surface(), ApiSurface::Cloud);
        assert_eq!(EndpointGroup::ZoneActions.surface(), ApiSurface::Dns);
        assert_eq!(EndpointGroup::StorageBoxes.surface(), ApiSurface::Storage);
    }

    #[test]
    fn public_errors_implement_payload_free_core_error() {
        fn assert_error<E: core::error::Error>() {}

        assert_error::<ActionRequestError>();
        assert_error::<CatalogRequestError>();
        assert_error::<CloudRequestError>();
        assert_error::<EndpointPathError>();
        assert_error::<FirewallRuleError>();
        assert_error::<IpValidationError>();
        assert_error::<LabelError>();
        assert_error::<LoadBalancerRequestError>();
        assert_error::<OfficialEndpointError>();
        assert_error::<PaginationError>();
        assert_error::<QueryError>();
        assert_error::<SourceQueryError>();
        assert_error::<HetznerQuotaError>();
        assert_error::<RrsetRequestError>();
        assert_error::<RobotFormError>();
        #[cfg(feature = "alloc")]
        {
            assert_error::<RobotCredentialError>();
            assert_error::<RobotCredentialRotationError>();
            assert_error::<RobotCredentialStateError>();
            assert_error::<RobotCancellationRequestError>();
            assert_error::<RobotCancellationValueError>();
        }
        assert_error::<SecurityRequestError>();
        assert_error::<ServerRequestError>();
        assert_error::<SortError>();
        assert_error::<ZoneRequestError>();
        assert_error::<ApiError<'static>>();

        assert_display(
            ActionRequestError::InvalidPath(EndpointPathError::Empty),
            "action endpoint path is invalid",
        );
        assert_display(
            CatalogRequestError::UnsupportedSorting,
            "catalog endpoint does not support sorting",
        );
        assert_display(
            CloudRequestError::InvalidName,
            "cloud resource name is invalid",
        );
        assert_display(EndpointPathError::Empty, "endpoint path is empty");
        assert_display(
            FirewallRuleError::InvalidPort,
            "firewall rule port is invalid",
        );
        assert_display(IpValidationError::HostBitsSet, "CIDR has host bits set");
        assert_display(LabelError::EmptyKey, "label key is empty");
        assert_display(
            LoadBalancerRequestError::InvalidPort,
            "load-balancer port is invalid",
        );
        assert_display(
            OfficialEndpointError::DestinationMismatch,
            "transport destination is not an official Hetzner endpoint",
        );
        assert_display(
            OfficialEndpointError::InvalidOfficialEndpoint,
            "official Hetzner endpoint is invalid",
        );
        assert_display(PaginationError::PageZero, "page number must be nonzero");
        assert_display(QueryError::EmptyKey, "query key is empty");
        assert_display(RrsetRequestError::InvalidName, "RRSet name is invalid");
        assert_display(
            RobotFormError::BufferTooSmall,
            "Robot form output buffer is too small",
        );
        assert_display(
            SecurityRequestError::EmptyName,
            "security resource name is empty",
        );
        assert_display(
            ServerRequestError::InvalidUserData,
            "server user data is invalid",
        );
        assert_display(SortError::Empty, "sort key is empty");
        assert_display(
            ZoneRequestError::InvalidZoneName,
            "DNS zone name is invalid",
        );
        assert_display(
            ApiError::new(
                crate::response::ApiErrorCode::InvalidInput,
                "sentinel-secret",
            ),
            "Hetzner API returned an error",
        );
        #[cfg(feature = "serde")]
        {
            assert_error::<ApiErrorResponse<'static>>();
            assert_error::<ResponseSizeError>();
            assert_error::<RobotDecodeError>();
            assert_error::<RobotCancellationDecodeError>();
            assert_error::<RrsetBodyError>();
            assert_display(
                ResponseSizeError::TooLarge,
                "provider response exceeds the parser size limit",
            );
            assert_display(
                RobotDecodeError::UnknownCode,
                "Robot error code is not source-locked",
            );
            assert_display(
                RrsetBodyError::SizeOverflow,
                "RRSet JSON size calculation overflowed",
            );
        }
    }

    fn assert_display(error: impl fmt::Display, expected: &str) {
        let mut output = DisplayBuffer::new();
        assert!(write!(&mut output, "{error}").is_ok());
        assert_eq!(output.as_str(), expected);
    }

    struct DisplayBuffer {
        bytes: [u8; 128],
        len: usize,
    }

    impl DisplayBuffer {
        const fn new() -> Self {
            Self {
                bytes: [0; 128],
                len: 0,
            }
        }

        fn as_str(&self) -> &str {
            core::str::from_utf8(self.bytes.get(..self.len).unwrap_or_default()).unwrap_or_default()
        }
    }

    impl Write for DisplayBuffer {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            let end = self.len.checked_add(value.len()).ok_or(fmt::Error)?;
            let target = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
            target.copy_from_slice(value.as_bytes());
            self.len = end;
            Ok(())
        }
    }
}
