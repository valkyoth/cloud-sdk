use cloud_sdk_scaleway::{
    cockpit::{Bounds, Source},
    endpoint::CockpitKind,
    identity::{ProjectId, Region, ResourceId},
};

pub fn source(kind: CockpitKind) -> Source<'static> {
    Source::new(
        ProjectId::new("11111111-2222-4333-8444-555555555555").expect("project"),
        Region::FrPar,
        kind,
        ResourceId::new("22222222-2222-4333-8444-555555555555").expect("source"),
    )
    .expect("origin")
}

pub const BOUNDS: Bounds = Bounds {
    request_bytes: 8192,
    response_bytes: 16_384,
    items: 32,
    points: 64,
    span_seconds: 3600,
};
