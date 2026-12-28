use super::super::serverless_jobs::{v1alpha1::api as v1, v1alpha2::api as v2};
use super::*;
use crate::{
    identity::{Region, ResourceId},
    wire::scalar::Timestamp,
};
use alloc::format;
use cloud_sdk::{
    action_polling::{ActionPollError, ActionPollLimits, ExponentialBackoff},
    retry::{MonotonicDuration as Ticks, MonotonicInstant as At},
};

const CREATED: &str = "2026-02-28T00:00:00Z";
const END: &str = "2026-02-28T00:01:00Z";
const PARENT: &str = "44444444-4444-4444-8444-444444444444";
const JOB: &str = "55555555-5555-4555-8555-555555555555";
const ACCEPT: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];

fn job() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn polling() -> JobPolling {
    JobPolling {
        limits: ok(ActionPollLimits::new(
            4,
            Ticks::new(20),
            Ticks::new(50),
            Ticks::new(100),
        )),
        backoff: ok(ExponentialBackoff::new(Ticks::new(5), Ticks::new(20), 2)),
        started: At::new(0),
    }
}
fn run(state: &str, fields: &str) -> alloc::string::String {
    format!(
        r#"{{"id":"{JOB}","job_definition_id":"{PARENT}","state":"{state}","region":"fr-par","created_at":"{CREATED}"{fields}}}"#
    )
}
fn get<'a>(path: &'a str, body: &'a str) -> MockExchange<'a> {
    let request = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(path)))
        .with_headers(ok(RequestHeaders::new(ACCEPT)));
    let reply = ResponseFixture::success(ok(FixtureBody::new(body.as_bytes())))
        .with_content_type("application/json");
    MockExchange::new(request, reply)
}

#[test]
fn jobs_waiting_uses_one_read_per_admission_and_binds_final_evidence() -> Result<()> {
    let path = format!("/serverless-jobs/v1alpha2/regions/fr-par/job-runs/{JOB}");
    let first = run("running", "");
    let last = run(
        "succeeded",
        &format!(r#","terminated_at":"{END}","exit_code":0"#),
    );
    let exchanges = [get(&path, &first), get(&path, &last)];
    let client = job().client::<v2::GetJobRun>(&exchanges);
    let mut watch = v2::GetJobRun::request(JOB)?.watch(
        &client,
        job().intent,
        ok(ResourceId::new(PARENT)),
        Timestamp::parse(CREATED)?,
        polling(),
    )?;
    let mut body = [0; 4096];
    let mut headers = [0; 1024];
    assert_eq!(
        ok(send(watch.poll_async(
            &|| At::new(0),
            WALL,
            &mut body,
            &mut headers
        ))),
        JobObservation::Delay(Ticks::new(5))
    );
    assert_eq!(
        ok(watch.poll_blocking(&|| At::new(2), WALL, &mut body, &mut headers)),
        JobObservation::Delay(Ticks::new(3))
    );
    assert_eq!(
        ok(ready(watch.poll_local_async(
            &|| At::new(5),
            WALL,
            &mut body,
            &mut headers
        ))),
        JobObservation::Succeeded
    );
    assert!(matches!(
        watch.poll_blocking(&|| At::new(8), WALL, &mut body, &mut headers),
        Err(JobWatchError::Before(ActionPollError::Terminal))
    ));
    assert!(watch.stopped());
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn legacy_run_rejects_reuse_and_never_treats_an_unknown_or_unfinished_state_as_success()
-> Result<()> {
    let path = format!("/serverless-jobs/v1alpha1/regions/fr-par/job-runs/{JOB}");
    for (body, expected) in [
        (run("new_state", ""), Some(JobObservation::Unconfirmed)),
        (run("succeeded", ""), Some(JobObservation::Unconfirmed)),
        (
            run(
                "failed",
                &format!(r#","terminated_at":"{END}","exit_code":1"#),
            ),
            Some(JobObservation::Failed),
        ),
        (
            run("canceled", &format!(r#","terminated_at":"{END}""#)),
            Some(JobObservation::Canceled),
        ),
        (run("running", "").replace(CREATED, END), None),
        (run("running", "").replace(PARENT, PROJECT), None),
    ] {
        let exchanges = [get(&path, &body)];
        let client = job().client::<v1::GetJobRun>(&exchanges);
        let mut watch = v1::GetJobRun::request(JOB)?.watch(
            &client,
            job().intent,
            ok(ResourceId::new(PARENT)),
            Timestamp::parse(CREATED)?,
            polling(),
        )?;
        let result = watch.poll_blocking(&|| At::new(1), WALL, &mut [0; 4096], &mut [0; 1024]);
        match expected {
            Some(state) => assert_eq!(ok(result), state),
            None => assert!(matches!(
                result,
                Err(JobWatchError::Identity(ContractError::Scope))
            )),
        }
        assert!(watch.stopped());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn cancellation_and_deadline_prevent_reads_and_late_success() -> Result<()> {
    use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};
    use core::cell::Cell;
    let empty = job().client::<v1::GetJobRun>(&[]);
    for cancel in [false, true] {
        let mut watcher = v1::GetJobRun::request(JOB)?.watch(
            &empty,
            job().intent,
            ok(ResourceId::new(PARENT)),
            Timestamp::parse(CREATED)?,
            polling(),
        )?;
        if cancel {
            watcher.cancel();
        }
        let Err(failure) =
            watcher.poll_blocking(&|| At::new(102), WALL, &mut [0; 4096], &mut [0; 1024])
        else {
            unreachable!("no read should have been admitted")
        };
        assert_eq!(failure.delivery_phase(), DeliveryPhase::NotSent);
        assert!(watcher.stopped());
    }
    let path = format!("/serverless-jobs/v1alpha2/regions/fr-par/job-runs/{JOB}");
    let payload = run(
        "succeeded",
        &format!(r#","terminated_at":"{END}","exit_code":0"#),
    );
    let exchanges = [get(&path, &payload)];
    let client = job().client::<v2::GetJobRun>(&exchanges);
    let mut watch = v2::GetJobRun::request(JOB)?.watch(
        &client,
        job().intent,
        ok(ResourceId::new(PARENT)),
        Timestamp::parse(CREATED)?,
        polling(),
    )?;
    let time = Cell::new(1);
    let clock = || At::new(time.replace(101));
    let Err(failure) = watch.poll_blocking(&clock, WALL, &mut [0; 4096], &mut [0; 1024]) else {
        unreachable!("late success")
    };
    assert_eq!(failure.delivery_phase(), DeliveryPhase::ResponseStarted);
    assert!(matches!(failure, JobWatchError::After(_)));
    assert!(watch.stopped());
    assert!(client.transport.is_complete());
    Ok(())
}
