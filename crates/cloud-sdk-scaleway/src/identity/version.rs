use super::IdentityError;

/// Upstream API stability, distinct from the SDK release.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseTrack {
    /// General availability.
    Stable,
    /// Pre-GA beta.
    Beta,
    /// Experimental alpha.
    Alpha,
}

/// Wire versions in the reviewed API inventory. No implicit default or upgrade.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApiVersion {
    /// v1.
    V1,
    /// v2.
    V2,
    /// v3.
    V3,
    /// v1alpha1.
    V1Alpha1,
    /// v1alpha2.
    V1Alpha2,
    /// v2alpha1.
    V2Alpha1,
    /// v1beta1.
    V1Beta1,
    /// v2beta1.
    V2Beta1,
}

#[cfg(feature = "serde")]
impl serde::Serialize for ApiVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for ApiVersion {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Version;
        impl serde::de::Visitor<'_> for Version {
            type Value = ApiVersion;
            fn expecting(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                out.write_str("a canonical Scaleway version")
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                ApiVersion::parse(value).map_err(E::custom)
            }
        }
        deserializer.deserialize_str(Version)
    }
}

impl ApiVersion {
    /// Parses an exact version segment without inferring support for a service.
    pub fn parse(value: &str) -> Result<Self, IdentityError> {
        match value {
            "v1" => Ok(Self::V1),
            "v2" => Ok(Self::V2),
            "v3" => Ok(Self::V3),
            "v1alpha1" => Ok(Self::V1Alpha1),
            "v1alpha2" => Ok(Self::V1Alpha2),
            "v2alpha1" => Ok(Self::V2Alpha1),
            "v1beta1" => Ok(Self::V1Beta1),
            "v2beta1" => Ok(Self::V2Beta1),
            _ => Err(IdentityError::UnknownVersion),
        }
    }

    /// Returns the canonical version segment.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
            Self::V3 => "v3",
            Self::V1Alpha1 => "v1alpha1",
            Self::V1Alpha2 => "v1alpha2",
            Self::V2Alpha1 => "v2alpha1",
            Self::V1Beta1 => "v1beta1",
            Self::V2Beta1 => "v2beta1",
        }
    }

    /// Reports the upstream stability of this interface.
    #[must_use]
    pub const fn track(self) -> ReleaseTrack {
        match self {
            Self::V1 | Self::V2 | Self::V3 => ReleaseTrack::Stable,
            Self::V1Alpha1 | Self::V1Alpha2 | Self::V2Alpha1 => ReleaseTrack::Alpha,
            Self::V1Beta1 | Self::V2Beta1 => ReleaseTrack::Beta,
        }
    }
}
