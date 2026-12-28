use cloud_sdk::transport::{CanonicalQuery, MAX_REQUEST_TARGET_BYTES, RequestTarget};
use cloud_sdk::{ServiceId, buffer::encode_snapshot_bounded};

use super::EndpointError;
use crate::identity::{ApiVersion, Locality, LocalityPolicy, Region, ResourceName, Zone};

/// One reviewed control-plane product, API version and exact locality.
///
/// The service ID must use the HTTP product slug (e.g. `vpc-gw`). No input
/// here can change the official origin. An operation's policy can only narrow
/// the product/version-level availability from the locked schemas.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControlPlane {
    service: ServiceId,
    version: ApiVersion,
    locality: Locality,
}

impl ControlPlane {
    /// Selects one route using an operation's reviewed locality metadata.
    pub fn new(
        service: ServiceId,
        version: ApiVersion,
        locality: Locality,
        operation: LocalityPolicy<'_>,
    ) -> Result<Self, EndpointError> {
        if !available(service.as_str(), version, locality)? || !operation.admits(locality) {
            return Err(EndpointError::UnsupportedLocality);
        }
        Ok(Self {
            service,
            version,
            locality,
        })
    }

    /// Returns the canonical service slug.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        self.service
    }

    /// Returns the exact version, including any pre-GA suffix.
    #[must_use]
    pub const fn version(self) -> ApiVersion {
        self.version
    }

    /// Returns the exact path locality.
    #[must_use]
    pub const fn locality(self) -> Locality {
        self.locality
    }

    // Both Generative schemas use v1 but only consumption limits belong
    // on the token-authenticated management origin.
    pub(super) fn admits_collection(self, collection: &str, has_child: bool) -> bool {
        !matches!(collection, "zones" | "regions")
            && (self.service.as_str() != "generative-apis"
                || (collection == "consumption-limits" && !has_child))
    }

    /// Writes a bounded canonical target for unreserved resource segments.
    ///
    /// The caller supplies only the tail, e.g. `servers`, not a leading slash
    /// or the product/version prefix. No bytes change on capacity failure.
    /// Use the returned target, never the unused tail of the buffer.
    pub fn target<'out>(
        self,
        tail: &[ResourceName<'_>],
        query: Option<CanonicalQuery<'_>>,
        output: &'out mut [u8],
    ) -> Result<RequestTarget<'out>, EndpointError> {
        if !tail
            .first()
            .is_some_and(|s| self.admits_collection(s.as_str(), tail.len() > 1))
        {
            return Err(EndpointError::RouteMismatch);
        }
        let len = encode_snapshot_bounded(
            (self, tail, query),
            output,
            MAX_REQUEST_TARGET_BYTES,
            EndpointError::Capacity,
            |(route, tail, query), writer| {
                writer.byte(b'/')?;
                writer.string(route.service.as_str())?;
                writer.byte(b'/')?;
                writer.string(route.version.as_str())?;
                match route.locality {
                    Locality::Global => {}
                    Locality::Regional(region) => {
                        writer.string("/regions/")?;
                        writer.string(region.as_str())?;
                    }
                    Locality::Zonal(zone) => {
                        writer.string("/zones/")?;
                        writer.string(zone.as_str())?;
                    }
                }
                for part in tail {
                    writer.byte(b'/')?;
                    writer.string(part.as_str())?;
                }
                if let Some(query) = query {
                    writer.byte(b'?')?;
                    writer.string(query.as_str())?;
                }
                Ok(())
            },
        )?;
        let text = super::written(output, len)?;
        RequestTarget::new(text).map_err(EndpointError::InvalidTarget)
    }
}

// Union of control-plane path parameter enums and reviewed SDK supplements.
// These are upper bounds, not evidence that an operation is implemented.
fn available(
    service: &str,
    version: ApiVersion,
    locality: Locality,
) -> Result<bool, EndpointError> {
    use ApiVersion::*;
    use LocalityPolicy::*;
    use Region::*;
    use Zone::*;

    const THREE: LocalityPolicy<'static> = Regions(&[FrPar, NlAms, PlWaw]);
    const FOUR: LocalityPolicy<'static> = Regions(&[FrPar, NlAms, PlWaw, ItMil]);
    const TWELVE: LocalityPolicy<'static> = Zones(&[
        FrPar1, FrPar2, FrPar3, NlAms1, NlAms2, NlAms3, PlWaw1, PlWaw2, PlWaw3, ItMil1, ItMil2,
        ItMil3,
    ]);

    let policy = match (service, version) {
        ("account", V3)
        | ("annotations" | "partner" | "generative-apis" | "vps", V1)
        | ("marketplace" | "billing", V2)
        | ("iam" | "environmental-footprint" | "mailbox" | "qaas" | "search", V1Alpha1)
        | ("product-catalog", V2Alpha1)
        | ("edge-services", V1Beta1)
        | ("billing" | "domain", V2Beta1) => Global,
        ("cockpit" | "dedibox", V1) if locality == Locality::Global => Global,
        ("inference" | "iot" | "mongodb", V1)
        | (
            "file"
            | "dataviz"
            | "kafka"
            | "messageq"
            | "mongodb"
            | "searchdb"
            | "serverless-sqldb"
            | "transactional-email",
            V1Alpha1,
        )
        | ("data-orchestrator", V1Alpha2)
        | ("datawarehouse", V1Beta1) => Regions(&[FrPar]),
        ("artifact-registry", V1Alpha1) => Regions(&[ItMil]),
        ("datalab", V1Beta1) => Regions(&[FrPar, ItMil]),
        ("audit-trail", V1Alpha1) | ("mnq", V1Beta1) => Regions(&[FrPar, NlAms]),
        ("rdb" | "webhosting", V1)
        | ("containers" | "functions" | "secret-manager", V1Beta1)
        | ("serverless-jobs", V1Alpha1 | V1Alpha2)
        | ("key-manager", V1Alpha1) => THREE,
        ("cockpit" | "containers" | "ipam" | "k8s" | "registry", V1)
        | ("interlink", V1Beta1)
        | ("s2s-vpn", V1Alpha1)
        | ("vpc", V2) => FOUR,
        ("apple-silicon", V1Alpha1) => Zones(&[FrPar1, FrPar3]),
        ("baremetal", V1 | V3) | ("flexible-ip", V1Alpha1) => {
            Zones(&[FrPar1, FrPar2, NlAms1, NlAms2, PlWaw2, PlWaw3])
        }
        ("dedibox", V1) => Zones(&[FrPar1, FrPar2, NlAms1]),
        ("redis", V1) => Zones(&[FrPar1, FrPar2, NlAms1, NlAms2, PlWaw1, PlWaw2]),
        ("autoscaling", V1Alpha2) | ("block", V1 | V1Alpha1) | ("instance", V2Alpha1) => TWELVE,
        ("lb", V1) => Zones(&[
            FrPar1, FrPar2, NlAms1, NlAms2, NlAms3, PlWaw1, PlWaw2, PlWaw3,
        ]),
        ("instance", V1) => Zones(&[
            FrPar1, FrPar2, FrPar3, NlAms1, NlAms2, NlAms3, PlWaw1, PlWaw2, PlWaw3, ItMil1,
        ]),
        ("vpc-gw", V2) => Zones(&[
            FrPar1, FrPar2, NlAms1, NlAms2, NlAms3, PlWaw1, PlWaw2, PlWaw3, ItMil1,
        ]),
        _ => return Err(EndpointError::UnsupportedServiceVersion),
    };
    Ok(policy.admits(locality))
}
