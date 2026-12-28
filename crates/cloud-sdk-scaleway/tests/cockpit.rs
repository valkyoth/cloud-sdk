//! Offline C65 provider integration, no credentials or runtime required.
#![cfg(feature = "cockpit")]

use cloud_sdk::{
    authentication::CredentialTimestamp, operation::PermitTimestamp, transport::DeliveryPhase,
};
use cloud_sdk_scaleway::{
    cockpit::*,
    credentials::{Credentials, ProductToken},
    endpoint::CockpitKind,
    identity::{ProjectId, Region, ResourceId},
    workflow::{Approval, Delivery, RemoteState, Resolution, Risk, WorkflowError},
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[path = "cockpit/admin.rs"]
mod admin;
#[path = "cockpit/delivery.rs"]
mod delivery;
#[path = "cockpit/fixture.rs"]
mod fixture;
#[path = "cockpit/matrix.rs"]
mod matrix;
#[path = "cockpit/queries.rs"]
mod queries;
#[path = "cockpit/replies.rs"]
mod replies;
#[path = "cockpit/selection.rs"]
mod selection;
use fixture::*;

const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
const SOURCE: &str = "22222222-2222-4333-8444-555555555555";
const SILENCE: &str = "33333333-2222-4333-8444-555555555555";
const SPAN: Span = Span {
    start: 1_700_000_000,
    end: 1_700_000_060,
};
const GRANTS: &[Grant] = &[
    Grant::ReadMetrics,
    Grant::ReadLogs,
    Grant::ReadTraces,
    Grant::MetricsRules,
    Grant::LogsRules,
    Grant::AlertManager,
];

fn source(kind: CockpitKind) -> Source<'static> {
    ok(Source::new(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        kind,
        ok(ResourceId::new(SOURCE)),
    ))
}

fn bounds() -> Bounds {
    Bounds {
        response_bytes: 4096,
        ..Bounds::default()
    }
}

fn prepared<'a>(request: Request<'a>, storage: &'a mut [u8]) -> Prepared<'a> {
    let source = source(ok(request.action()).descriptor().kind);
    ok(request.prepare(source, bounds(), storage))
}
