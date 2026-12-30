//! Offline signed dispatch, all admitted operations, lifecycle and cancellation.
#![cfg(any(feature = "queues", feature = "topics"))]

extern crate alloc;

use cloud_sdk::{
    authentication::CredentialAttemptStatus,
    transport::{DeliveryPhase, StatusCode, TransportFailure},
};
use cloud_sdk_scaleway::{
    credentials::{AccessKeyPair, Credentials},
    messaging::{
        Action, Budget, Completion, Error, Intent, Observation, Operation, Permissions, Prepared,
        Region, Scope, Scratch, Session,
    },
    wire::aws_query::Service,
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[cfg(feature = "queues")]
#[path = "messaging_submit/delivery.rs"]
mod delivery;
#[path = "messaging_submit/fixture.rs"]
mod fixture;
#[cfg(feature = "queues")]
#[path = "messaging_submit/queues.rs"]
mod queues;
#[cfg(feature = "topics")]
#[path = "messaging_submit/topics.rs"]
mod topics;
use fixture::*;
#[path = "messaging_submit/witness.rs"]
mod witness;

const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
const OWNER: &str = "project-11111111-2222-4333-8444-555555555555";

fn scope() -> Scope {
    ok(Scope::new(Region::FrPar, PROJECT))
}

fn prepare<T: Operation>(input: T, storage: &mut [u8]) -> Prepared<'_, T> {
    let intent = ok(Intent::new(scope(), T::ACTION, T::ACTION.effect()));
    ok(input.prepare(intent, storage))
}

fn envelope(action: Action, result: Option<&str>) -> String {
    let ns = match action.service() {
        Service::Sqs => "http://queue.amazonaws.com/doc/2012-11-05/",
        Service::Sns => "http://sns.amazonaws.com/doc/2010-03-31/",
    };
    let name = action.name();
    let result = result
        .map(|s| format!("<{name}Result>{s}</{name}Result>"))
        .unwrap_or_default();
    format!(
        r#"<{name}Response xmlns="{ns}">{result}<ResponseMetadata><RequestId>fixture-1</RequestId></ResponseMetadata></{name}Response>"#
    )
}

fn exercise<T: Operation + Send + Sync>(
    session: &mut Session<'_>,
    request: impl Fn() -> T,
    result: Option<&str>,
) -> Result<T::Output, Error> {
    let scope = scope();
    let mut mock = Mock::new(&scope, T::ACTION.service(), envelope(T::ACTION, result));
    let mut storage = [0; 8192];
    let mut buffers = Buffers::new();
    let first = prepare(request(), &mut storage);
    witness::check_wire(&first);
    mock.expected = first.body().to_vec();
    let before = session.high_water_mark();
    let response = session.submit_blocking(
        &mock,
        first,
        next_nonce(session)?,
        budget_for(T::ACTION),
        now,
        buffers.scratch(),
    )?;
    assert!(response.request_id.with_text(|s| s == "fixture-1"));
    assert_eq!(storage, [0; 8192]);
    buffers.cleared();
    let second = prepare(request(), &mut storage);
    let response = send(session.submit_async(
        &mock,
        second,
        next_nonce(session)?,
        budget_for(T::ACTION),
        now,
        buffers.scratch(),
    ))?;
    assert!(response.request_id.with_text(|s| s == "fixture-1"));
    buffers.cleared();
    let third = prepare(request(), &mut storage);
    let local = alloc::rc::Rc::new(now());
    let response = ready(session.submit_local_async(
        &mock,
        third,
        next_nonce(session)?,
        budget_for(T::ACTION),
        || *local,
        buffers.scratch(),
    ))?;
    assert_eq!(mock.calls(), 3);
    assert_eq!(storage, [0; 8192]);
    buffers.cleared();
    let record = session.last_submission().ok_or(Error::Response)?;
    assert_eq!(record.nonce.checked_sub(before), Some(3));
    assert_eq!(record.phase, DeliveryPhase::ResponseStarted);
    assert_eq!(record.completion, Completion::Checked);
    assert_eq!(record.status, Some(200));
    assert_eq!(
        record.delivery,
        cloud_sdk_scaleway::workflow::Delivery::Checked
    );
    assert_eq!(record.action, T::ACTION);
    assert!(!record.needs_reconciliation());
    witness::verified(T::ACTION);
    Ok(response.value)
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn build_official_clients_without_io() {
    let scope = scope();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut audience, None);
    let bind = || session(scope, Service::Sqs, &owner);
    #[cfg(feature = "blocking-rustls")]
    {
        assert!(matches!(
            bind().blocking_rustls(10, 11),
            Err(Error::Deadline)
        ));
        let client = ok(bind().blocking_rustls(30, 5));
        assert_eq!(client.session().generation(), owner.status().0);
        assert!(client.into_session().last_submission().is_none());
    }
    #[cfg(feature = "async-rustls")]
    {
        assert!(matches!(bind().async_rustls(301, 5), Err(Error::Deadline)));
        let client = ok(bind().async_rustls(30, 5));
        assert_eq!(client.session().generation(), owner.status().0);
        assert!(client.into_session().last_submission().is_none());
    }
}
