use super::*;
use cloud_sdk::retry::{MonotonicDuration as Duration, MonotonicInstant as Instant};

fn schedule(observations: u32, single: u64, total: u64, elapsed: u64) -> ScheduleLimits {
    fixture(ScheduleLimits::new(
        observations,
        Duration::new(single),
        Duration::new(total),
        Duration::new(elapsed),
    ))
}

fn gate(scope: RateScope<'static>) -> RateGate<'static> {
    RateGate::new(scope, schedule(10, 10_000, 20_000, 60_000), Instant::new(0))
}

fn throttled(
    scope: RateScope<'static>,
    wall: u64,
    retry: Option<&[u8]>,
    requests: Option<&[u8]>,
    tokens: Option<&[u8]>,
) -> RateMetadata<'static> {
    let mut storage = [0; 1024];
    let mut headers = ResponseHeaders::new(&mut storage);
    if let Some(value) = retry {
        push(&mut headers, "retry-after", value);
    }
    if let Some(value) = requests {
        push(&mut headers, "x-ratelimit-limit-requests", b"600");
        push(&mut headers, "x-ratelimit-remaining-requests", b"0");
        push(&mut headers, "x-ratelimit-reset-requests", value);
    }
    if let Some(value) = tokens {
        push(&mut headers, "x-ratelimit-limit-tokens", b"100");
        push(&mut headers, "x-ratelimit-remaining-tokens", b"0");
        push(&mut headers, "x-ratelimit-reset-tokens", value);
    }
    fixture(RateMetadata::from_headers(
        scope,
        RateHeaders::Generative,
        &headers,
        WallClockTimestamp::new(wall),
    ))
}

fn wait(until: u64, remaining: u64) -> GateDecision {
    GateDecision::Wait {
        until: Instant::new(until),
        delay: Duration::new(remaining),
    }
}

#[test]
fn subsecond_and_standard_waits_merge_without_double_charging() -> Result<(), ProgressError> {
    let scope = rate_scope();
    let mut gate = gate(scope);
    assert_eq!(RateGate::no_retries().max_attempts().get(), 1);
    assert_eq!(gate.check(scope, Instant::new(0))?, GateDecision::Ready);
    let first = throttled(scope, 0, None, Some(b"35ms"), Some(b"250ms"));
    assert_eq!(gate.observe(first, Instant::new(10))?, wait(260, 250));
    let overlapping = throttled(scope, 0, None, Some(b"5ms"), None);
    assert_eq!(gate.observe(overlapping, Instant::new(50))?, wait(260, 210));
    assert_eq!(gate.charged(), Duration::new(250));
    let second = throttled(scope, 0, Some(b"2"), None, Some(b"15ms"));
    assert_eq!(gate.observe(second, Instant::new(100))?, wait(2100, 2000));
    assert_eq!(gate.charged(), Duration::new(2090));
    assert_eq!(gate.check(scope, Instant::new(2099))?, wait(2100, 1));
    assert_eq!(gate.check(scope, Instant::new(2100))?, GateDecision::Ready);
    let third = throttled(scope, 4, Some(b"0"), Some(b"1.2s"), None);
    assert_eq!(gate.observe(third, Instant::new(4000))?, wait(5200, 1200));
    assert_eq!(gate.charged(), Duration::new(3290));
    assert_eq!(gate.observations(), 4);
    Ok(())
}

#[test]
fn foreign_metadata_cannot_change_independent_gates() -> Result<(), ProgressError> {
    let scope = rate_scope();
    let mut active = gate(scope);
    let _ = active.observe(throttled(scope, 0, Some(b"1"), None, None), Instant::new(0))?;
    for other in [
        RateScope::new(service_id!("account"), value("other-account")),
        RateScope::new(service_id!("iam"), value("fixture-account")),
        scope.with_partition(value("other-model")),
    ] {
        let mut independent = gate(other);
        assert_eq!(
            active.check(other, Instant::new(u64::MAX)),
            Err(ProgressError::ScopeMismatch)
        );
        assert_eq!(
            active.observe(
                throttled(other, 99, Some(b"9"), None, None),
                Instant::new(1000)
            ),
            Err(ProgressError::ScopeMismatch)
        );
        assert_eq!(
            independent.check(other, Instant::new(50))?,
            GateDecision::Ready
        );
    }
    assert_eq!(active.check(scope, Instant::new(100))?, wait(1000, 900));
    active.cancel();
    assert_eq!(
        active.check(scope, Instant::new(1000)),
        Err(ProgressError::Cancelled)
    );
    assert_eq!(
        active.observe(throttled(scope, 1, None, None, None), Instant::new(1000)),
        Err(ProgressError::Cancelled)
    );
    Ok(())
}

#[test]
fn clock_rollbacks_and_stale_dates_close_the_gate() -> Result<(), ProgressError> {
    let scope = rate_scope();
    let mut dated = gate(scope);
    let date = b"Thu, 01 Jan 1970 00:00:10 GMT";
    let observation = throttled(scope, 8, Some(date), None, None);
    assert_eq!(
        dated.observe(observation, Instant::new(0))?,
        wait(2000, 2000)
    );
    let rollback = throttled(scope, 7, None, None, None);
    let wall_error = ProgressError::Delay(DelayDecisionError::ClockRollback);
    assert_eq!(dated.observe(rollback, Instant::new(10)), Err(wall_error));
    assert_eq!(dated.check(scope, Instant::new(5000)), Err(wall_error));
    assert_eq!(dated.observations(), 1);
    let mut stale = gate(scope);
    assert_eq!(
        stale.observe(
            throttled(scope, 11, Some(date), None, None),
            Instant::new(100)
        ),
        Err(ProgressError::Delay(DelayDecisionError::PastTimestamp))
    );
    let mut backwards = gate(scope);
    let _ = backwards.check(scope, Instant::new(200))?;
    assert_eq!(
        backwards.check(scope, Instant::new(199)),
        Err(ProgressError::InvalidClock)
    );
    assert_eq!(
        backwards.check(scope, Instant::new(201)),
        Err(ProgressError::InvalidClock)
    );
    Ok(())
}

#[test]
fn decision_delay_and_elapsed_budgets_are_hard_stops() -> Result<(), ProgressError> {
    let scope = rate_scope();
    let zero = Duration::new(0);
    assert_eq!(
        ScheduleLimits::new(0, zero, zero, Duration::new(1)),
        Err(ProgressError::ScheduleBudget)
    );
    assert_eq!(
        ScheduleLimits::new(1, zero, zero, zero),
        Err(ProgressError::ScheduleBudget)
    );
    let mut once = RateGate::new(scope, schedule(1, 0, 0, 100), Instant::new(0));
    let immediate = || throttled(scope, 0, Some(b"0"), None, None);
    assert_eq!(
        once.observe(immediate(), Instant::new(0))?,
        GateDecision::Ready
    );
    assert_eq!(
        once.observe(immediate(), Instant::new(0)),
        Err(ProgressError::ScheduleBudget)
    );
    assert_eq!(once.observations(), 1);
    let positive = || throttled(scope, 0, None, Some(b"20ms"), None);
    for limits in [
        schedule(4, 19, 100, 1000),
        schedule(4, 20, 19, 1000),
        schedule(4, 20, 100, 20),
    ] {
        let mut bounded = RateGate::new(scope, limits, Instant::new(10));
        assert_eq!(
            bounded.observe(positive(), Instant::new(10)),
            Err(ProgressError::ScheduleBudget)
        );
        assert_eq!(bounded.charged(), zero);
        assert_eq!(
            bounded.check(scope, Instant::new(50)),
            Err(ProgressError::ScheduleBudget)
        );
    }
    let mut total = RateGate::new(scope, schedule(4, 20, 39, 1000), Instant::new(10));
    let _ = total.observe(positive(), Instant::new(10))?;
    assert_eq!(
        total.observe(positive(), Instant::new(30)),
        Err(ProgressError::ScheduleBudget)
    );
    assert_eq!(total.charged(), Duration::new(20));
    let mut elapsed = RateGate::new(scope, schedule(4, 20, 20, 40), Instant::new(10));
    assert_eq!(elapsed.observe(positive(), Instant::new(10))?, wait(30, 20));
    assert_eq!(
        elapsed.check(scope, Instant::new(50)),
        Err(ProgressError::ScheduleBudget)
    );
    Ok(())
}

#[test]
fn delay_overflow_never_wraps_or_clamps() {
    let scope = rate_scope();
    let start = Instant::new(u64::MAX - 2);
    let mut overflow = RateGate::new(scope, schedule(1, 10, 10, 20), start);
    assert_eq!(
        overflow.observe(throttled(scope, 0, None, Some(b"3ms"), None), start),
        Err(ProgressError::InvalidClock)
    );
    let mut huge = RateGate::new(
        scope,
        schedule(1, u64::MAX, u64::MAX, u64::MAX),
        Instant::new(0),
    );
    let retry = throttled(scope, 0, Some(b"18446744073709552"), None, None);
    assert_eq!(
        huge.observe(retry, Instant::new(0)),
        Err(ProgressError::InvalidClock)
    );
    let mut capped = gate(scope);
    let too_long = throttled(scope, 0, Some(b"11"), None, None);
    assert_eq!(
        capped.observe(too_long, Instant::new(0)),
        Err(ProgressError::Delay(DelayDecisionError::MaximumExceeded))
    );
}

#[test]
fn malformed_metadata_closes_only_the_matching_gate() -> Result<(), ProgressError> {
    let scope = rate_scope();
    let mut gate = gate(scope);
    let mut storage = [0; 320];
    let mut headers = ResponseHeaders::new(&mut storage);
    push(&mut headers, "x-ratelimit-limit-requests", b"2");
    push(&mut headers, "x-ratelimit-remaining-requests", b"1");
    push(&mut headers, "x-ratelimit-reset-requests", b"50s");
    let profile = RateHeaders::Generative;
    let wall = WallClockTimestamp::new(0);
    let now = Instant::new(1);
    // A nonempty bucket's long reset is not a cooldown.
    assert_eq!(
        gate.observe_headers(scope, profile, &headers, wall, now)?,
        GateDecision::Ready
    );
    push(&mut headers, "retry-after", b"18446744073709551616");
    assert_eq!(
        gate.observe_headers(foreign().rate_scope(), profile, &headers, wall, now),
        Err(ProgressError::ScopeMismatch)
    );
    assert_eq!(gate.check(scope, now)?, GateDecision::Ready);
    let error = ProgressError::RetryAfter(RetryAfterError::Overflow);
    assert_eq!(
        gate.observe_headers(scope, profile, &headers, wall, now),
        Err(error)
    );
    assert_eq!(gate.check(scope, now), Err(error));
    assert_eq!(gate.observations(), 1);
    assert_eq!(gate.charged(), Duration::new(0));
    Ok(())
}
