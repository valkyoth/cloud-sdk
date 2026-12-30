//! C65a offline wire, delivery and negative fixtures.
#![cfg(feature = "remote-read")]

use cloud_sdk::{
    authentication::CredentialTimestamp, operation::PermitTimestamp, transport::DeliveryPhase,
};
use cloud_sdk_scaleway::{
    cockpit::{Bounds, Completion, Grant, Observation, Scratch, Source, remote_read::*},
    credentials::{Credentials, ProductToken},
    endpoint::CockpitKind,
    identity::{ProjectId, Region, ResourceId},
    workflow::Approval,
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[path = "remote_read/admission.rs"]
mod admission;
#[path = "remote_read/codec.rs"]
mod codec;
#[path = "remote_read/delivery.rs"]
mod delivery;
#[path = "remote_read/fixture.rs"]
mod fixture;
#[path = "remote_read/selection.rs"]
mod selection;
use fixture::*;

type Test<T = ()> = Result<T, Box<dyn core::error::Error>>;
const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
const SOURCE: &str = "22222222-2222-4333-8444-555555555555";
const QUERIES: &[Query<'_>] = &[Query {
    start_ms: 1,
    end_ms: 2,
    matchers: &[Matcher::equal("__name__", "up")],
}];

// Independent literals: one raw block each. Request has one equality
// selector and packed [SAMPLES]; response contains up = 1 at 1ms.
const POST: &[u8] =
    b"\x19\x60\x0a\x14\x08\x01\x10\x02\x1a\x0e\x12\x08__name__\x1a\x02up\x12\x01\x00";
const REPLY: &[u8] = b"\x21\x80\x0a\x1f\x0a\x1d\x0a\x0e\x0a\x08__name__\x12\x02up\x12\x0b\x09\x00\x00\x00\x00\x00\x00\xf0\x3f\x10\x01";

fn source() -> Test<Source<'static>> {
    Ok(Source::new(
        ProjectId::new(PROJECT)?,
        Region::FrPar,
        CockpitKind::Metrics,
        ResourceId::new(SOURCE)?,
    )?)
}

fn bounds() -> Bounds {
    Bounds {
        response_bytes: 4096,
        ..Bounds::default()
    }
}

fn prepare(storage: &mut [u8]) -> Test<Prepared<'_>> {
    Ok(Prepared::new(source()?, QUERIES, bounds(), storage)?)
}

fn check(response: &Response) -> Test {
    let [result] = response.results() else {
        return Err("result count".into());
    };
    let [series] = result.series() else {
        return Err("series count".into());
    };
    let [label] = series.labels() else {
        return Err("label count".into());
    };
    label.with_pair(|k, v| assert_eq!((k, v), ("__name__", "up")));
    let [sample] = series.samples() else {
        return Err("sample count".into());
    };
    assert_eq!(sample.timestamp_ms(), 1);
    assert_eq!(sample.value().to_bits(), 1.0f64.to_bits());
    assert_eq!(format!("{response:?}"), "RemoteReadResponse([redacted])");
    Ok(())
}

#[test]
fn remote_read_exact_post_and_decode_all_three_modes() -> Test {
    let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
    let owner = owner(source()?, &mut host, &mut audience)?;
    let mut session = session(&owner)?;
    let mock = Mock::new(&mut target)?;
    for mode in 1..=3 {
        let mut buffers = Buffers::new();
        let mut storage = [9; 128];
        let p = prepare(&mut storage)?;
        assert_eq!(p.body_len(), POST.len());
        assert_eq!(format!("{p:?}"), "RemoteRead([redacted])");
        let budget = budget()?;
        let scratch = buffers.scratch();
        let nonce = next_nonce(&session)?;
        assert_eq!(nonce, mode);
        let result = match mode {
            1 => session.submit_blocking(&mock, p, nonce, budget, now, scratch),
            2 => send(session.submit_async(&mock, p, nonce, budget, now, scratch))?,
            _ => {
                let local = core::cell::Cell::new(now());
                ready(session.submit_local_async(&mock, p, nonce, budget, || local.get(), scratch))?
            }
        }?;
        buffers.cleared();
        assert_eq!(storage, [0; 128]);
        check(&result)?;
        let record = session.last_submission().ok_or("missing record")?;
        assert_eq!(record.nonce, nonce);
        assert_eq!(record.status, Some(200));
        assert_eq!(record.phase, DeliveryPhase::ResponseStarted);
        assert_eq!(record.completion, Completion::Checked);
        assert!(!record.needs_reconciliation());
    }
    assert_eq!(mock.calls(), 3);
    assert_eq!(session.high_water_mark(), 3);
    Ok(())
}
