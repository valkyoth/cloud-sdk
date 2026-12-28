//! External consumers use the provider without changing neutral taxonomies.

use cloud_sdk::{ProviderMarker, ServiceMarker};
use cloud_sdk_scaleway::{
    SCALEWAY_PROVIDER_ID, Scaleway,
    identity::{ApiVersion, ReleaseTrack},
    service::{Control, Generative, SERVICES},
};

#[test]
fn service_names_are_unique_and_provider_owned() {
    assert_eq!(Scaleway::ID, SCALEWAY_PROVIDER_ID);
    assert_eq!(<Control as ServiceMarker>::Provider::ID, Scaleway::ID);
    assert_ne!(Control::ID, Generative::ID);
    assert_eq!(SERVICES.len(), 7);
    for service in SERVICES {
        assert_eq!(SERVICES.iter().filter(|item| *item == service).count(), 1);
    }
}

#[test]
fn tracks_have_exact_spellings() {
    for (wire, track) in [
        ("v1", ReleaseTrack::Stable),
        ("v2", ReleaseTrack::Stable),
        ("v3", ReleaseTrack::Stable),
        ("v1alpha1", ReleaseTrack::Alpha),
        ("v1alpha2", ReleaseTrack::Alpha),
        ("v2alpha1", ReleaseTrack::Alpha),
        ("v1beta1", ReleaseTrack::Beta),
        ("v2beta1", ReleaseTrack::Beta),
    ] {
        let version = ApiVersion::parse(wire);
        assert_eq!(version.map(ApiVersion::as_str), Ok(wire));
        assert_eq!(version.map(ApiVersion::track), Ok(track));
        #[cfg(feature = "serde")]
        {
            let json = format!("\"{wire}\"");
            assert_eq!(serde_json::from_str::<ApiVersion>(&json).ok(), version.ok());
            assert_eq!(
                version.ok().and_then(|v| serde_json::to_string(&v).ok()),
                Some(json)
            );
        }
    }
    for bad in ["v0", "v01", "v1Beta1", "v1alpha3", "v1/", " v2", "latest"] {
        assert!(ApiVersion::parse(bad).is_err());
        #[cfg(feature = "serde")]
        assert!(serde_json::from_str::<ApiVersion>(&format!("\"{bad}\"")).is_err());
    }
}
