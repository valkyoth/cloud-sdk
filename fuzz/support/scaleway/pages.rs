//! Progress bookkeeping, continuation identity and erased transient storage.
use cloud_sdk::{
    authentication::ScopeValue,
    operation_id,
    pagination::{CursorDigest, PaginationError, PaginationLimits},
    rate_limit::WallClockTimestamp,
    retry::{MonotonicDuration, MonotonicInstant},
    service_id,
    transport::{EndpointIdentity, EndpointScheme, HeaderSensitivity, ResponseHeaders},
};
use cloud_sdk_scaleway::progress::*;

fn scope(selection: &'static str) -> PageScope<'static> {
    PageScope::new(
        RateScope::new(
            service_id!("account"),
            ScopeValue::new("fixture").expect("account"),
        ),
        operation_id!("list_projects"),
        EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/").expect("origin"),
        ScopeValue::new(selection).expect("selection"),
    )
    .expect("page scope")
}
fn limits() -> PageLimits {
    PageLimits::new(PaginationLimits::new(4, 8, 64).expect("limits"), 512).expect("byte limit")
}

fn token<'a>(input: &[u8], scratch: &'a mut [u8]) -> Result<NextCursor<'a>, ProgressError> {
    let mut buffer = input.to_vec();
    let result =
        NextCursor::transfer_from(scope("ordered"), &mut buffer, scratch, limits(), |seen| {
            assert_eq!(seen, input);
            CursorDigest::new(*cloud_sdk_scaleway::storage::Checksum::of(seen).bytes())
        });
    assert!(buffer.iter().all(|b| *b == 0));
    result
}

fn cursor(data: &[u8]) -> bool {
    let mut scratch = [0xa5; 64];
    let mut active = [0xa5; 64];
    let mut history = [0xa5; 192];
    let s = scope("ordered");
    let page =
        || PageObservation::new(s, 1, 16, None, &ResponseHeaders::new(&mut [])).expect("page");
    {
        let Ok(next) = token(data, &mut scratch) else {
            assert!(scratch.iter().all(|v| *v == 0));
            return false;
        };
        assert_eq!(format!("{next:?}"), "NextCursor([redacted])");
        let mut pages = CursorPager::new(
            s,
            CursorKind::PageToken,
            PageSize::standard(2).expect("size"),
            TotalSource::Absent,
            limits(),
            &mut active,
            &mut history,
        )
        .expect("pager");
        assert!(pages.next_request(scope("reversed")).is_err());
        let first = pages.next_request(s).expect("start").expect("first");
        first.with_cursor(|v| assert!(v.is_none()));
        let before = first.accept(page(), Some(next), None).expect("progress");
        assert!(scratch.iter().all(|v| *v == 0));
        assert_eq!(before.items, 1);
        let second = pages.next_request(s).expect("advance").expect("second");
        second.with_cursor(|v| assert_eq!(v, Some(data)));
        assert_eq!(second.remaining_bytes(), 496);
        let repeated = token(data, &mut scratch).expect("same cursor");
        assert_eq!(
            second.accept(page(), Some(repeated), None),
            Err(ProgressError::Pagination(PaginationError::CursorCycle))
        );
        assert_eq!(pages.progress(), before);
        pages.cancel();
        assert!(pages.next_request(s).is_err());
    }
    assert!(
        active
            .iter()
            .chain(&scratch)
            .chain(&history)
            .all(|b| *b == 0)
    );
    true
}

fn numbered(data: &[u8]) {
    let s = scope("ordered");
    let mut pager = NumberedPager::new(
        s,
        SizeParameter::PageSize,
        PageSize::standard(2).expect("size"),
        TotalSource::Body,
        limits(),
    )
    .expect("pager");
    let mut bytes = [0; 512];
    let mut headers = ResponseHeaders::new(&mut bytes);
    if headers
        .try_push("x-total-count", data, HeaderSensitivity::Public)
        .is_ok()
    {
        let ok = PageObservation::new(s, 2, 12, Some(3), &headers).is_ok();
        let valid = data.iter().all(u8::is_ascii_digit)
            && core::str::from_utf8(data)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                == Some(3);
        assert_eq!(ok, valid);
    }
    let entries = usize::from(data.first().copied().unwrap_or_default() % 4);
    let total = u64::from(data.last().copied().unwrap_or_default() % 9);
    let page = PageObservation::new(s, entries, 16, Some(total), &ResponseHeaders::new(&mut []))
        .expect("observation");
    let start = pager.progress();
    let first = pager.next_request(s).expect("start").expect("first");
    match first.accept(page) {
        Ok(p) => {
            assert!(entries <= 2 && p.items <= total);
            assert_eq!(p.pages, 1);
            assert_eq!(p.body_bytes, 16);
            assert_eq!(p.complete, p.items == total);
        }
        Err(_) => assert_eq!(pager.progress(), start),
    }
}

fn quota(data: &[u8]) {
    let mut buffer = [0; 512];
    let mut headers = ResponseHeaders::new(&mut buffer);
    if headers
        .try_push(
            "x-ratelimit-reset-requests",
            data,
            HeaderSensitivity::Public,
        )
        .is_err()
    {
        return;
    }
    let key = scope("ordered").rate_scope();
    let wall = WallClockTimestamp::new(0);
    let profile = RateHeaders::Generative;
    assert!(RateMetadata::from_headers(key, profile, &headers, wall).is_err());
    // Two exhausted buckets and an independent one-second HTTP cooldown.
    for (name, value) in [
        ("x-ratelimit-limit-requests", "2"),
        ("x-ratelimit-remaining-requests", "0"),
        ("x-ratelimit-limit-tokens", "10"),
        ("x-ratelimit-remaining-tokens", "0"),
        ("x-ratelimit-reset-tokens", "1001ms"),
        ("retry-after", "1"),
    ] {
        if headers
            .try_push(name, value.as_bytes(), HeaderSensitivity::Public)
            .is_err()
        {
            return;
        }
    }
    let now = MonotonicInstant::new(10);
    let limits = ScheduleLimits::new(
        2,
        MonotonicDuration::new(60000),
        MonotonicDuration::new(60000),
        MonotonicDuration::new(60001),
    )
    .expect("schedule");
    let mut gate = RateGate::new(key, limits, now);
    let result = gate.observe_headers(key, profile, &headers, wall, now);
    let expected = ResetDuration::parse(data)
        .ok()
        .map(|delay| delay.milliseconds().max(1001));
    if let Some(wait) = expected.filter(|ms| *ms <= 60000) {
        let until = MonotonicInstant::new(10 + wait);
        let delay = MonotonicDuration::new(wait);
        assert_eq!(result, Ok(GateDecision::Wait { until, delay }));
        assert_eq!(gate.charged(), delay);
        assert_eq!(gate.check(key, until), Ok(GateDecision::Ready));
        gate.cancel();
        assert_eq!(gate.check(key, until), Err(ProgressError::Cancelled));
    } else {
        assert!(result.is_err());
        assert_eq!(gate.observations(), 0);
        assert_eq!(gate.check(key, now), result);
    }
}

pub fn exercise(data: &[u8]) -> bool {
    numbered(data);
    quota(data);
    let mut buffer = [0; 512];
    let mut headers = ResponseHeaders::new(&mut buffer);
    if headers
        .try_push("retry-after", data, HeaderSensitivity::Public)
        .is_ok()
        && let Ok(meta) = RateMetadata::from_headers(
            scope("ordered").rate_scope(),
            RateHeaders::RetryAfterOnly,
            &headers,
            WallClockTimestamp::new(0),
        )
    {
        assert!(meta.requests().is_none() && meta.tokens().is_none());
    }
    if let Ok(reset) = ResetDuration::parse(data) {
        let canonical = format!("{}ms", reset.milliseconds());
        assert_eq!(ResetDuration::parse(canonical.as_bytes()), Ok(reset));
    }
    cursor(data)
}
