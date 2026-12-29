//! Progress bookkeeping, continuation identity and erased transient storage.
use cloud_sdk::{
    authentication::ScopeValue,
    operation_id,
    pagination::{CursorDigest, PaginationError, PaginationLimits},
    rate_limit::{DelaySeconds, RetryAfter, WallClockTimestamp},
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

// Totals 0..=8 always fit the four-request budget. Independently predict
// each boundary, including the empty first page and a full terminal page.
fn numbered(total: u8, counts: &[u8], drift: bool) -> bool {
    let s = scope("ordered");
    let mut pager = NumberedPager::new(
        s,
        SizeParameter::PageSize,
        PageSize::standard(2).expect("size"),
        TotalSource::Body,
        limits(),
    )
    .expect("pager");
    let mut supplied = counts.iter().copied();
    let pages = u32::from(total).div_ceil(2).max(1);
    for number in 1..=pages {
        let before = pager.progress();
        let pending = pager
            .next_request(s)
            .expect("advance")
            .expect("numbered page");
        assert_eq!(pending.page().get(), u64::from(number));
        assert_eq!(pending.size(), ("page_size", 2));
        assert_eq!(pending.remaining_bytes(), 512 - before.body_bytes);

        let expected = (u64::from(total) - u64::from(number - 1) * 2).min(2);
        let count = supplied.next().map_or(expected, u64::from);
        let changed = number == 2 && drift;
        let observed = u64::from(total) + u64::from(changed);
        let page = PageObservation::new(
            s,
            usize::try_from(count).expect("bounded count"),
            16,
            Some(observed),
            &ResponseHeaders::new(&mut []),
        )
        .expect("observation");
        let result = pending.accept(page);
        if changed || count != expected {
            let reason = if changed {
                PaginationError::TraversalChanged
            } else if count == 0 && number < pages {
                PaginationError::EmptyPageWithContinuation
            } else {
                PaginationError::InvalidEntryCount
            };
            assert_eq!(result, Err(ProgressError::Pagination(reason)));
            assert_eq!(pager.progress(), before);
            assert!(matches!(
                pager.next_request(s),
                Err(ProgressError::Cancelled)
            ));
            return false;
        }
        let committed = PageProgress {
            pages: number,
            items: (u64::from(number) * 2).min(u64::from(total)),
            body_bytes: u64::from(number) * 16,
            total: Some(u64::from(total)),
            complete: number == pages,
        };
        assert_eq!(result, Ok(committed));
        assert_eq!(pager.progress(), committed);
    }
    assert!(pager.next_request(s).expect("completed").is_none());
    true
}

fn totals(data: &[u8]) {
    let mut bytes = [0; 512];
    let mut headers = ResponseHeaders::new(&mut bytes);
    if headers
        .try_push("x-total-count", data, HeaderSensitivity::Public)
        .is_ok()
    {
        let ok = PageObservation::new(scope("ordered"), 2, 12, Some(3), &headers).is_ok();
        let valid = data.iter().all(u8::is_ascii_digit)
            && core::str::from_utf8(data)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                == Some(3);
        assert_eq!(ok, valid);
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

fn retry_after(data: &[u8]) -> Option<RetryAfter> {
    let mut buffer = [0; 512];
    let mut headers = ResponseHeaders::new(&mut buffer);
    headers
        .try_push("retry-after", data, HeaderSensitivity::Public)
        .ok()?;
    let result = RateMetadata::from_headers(
        scope("ordered").rate_scope(),
        RateHeaders::RetryAfterOnly,
        &headers,
        WallClockTimestamp::new(0),
    );
    if data.iter().all(u8::is_ascii_digit) {
        let seconds = core::str::from_utf8(data)
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        assert_eq!(result.is_ok(), seconds.is_some());
        assert_eq!(
            result.as_ref().ok().and_then(RateMetadata::retry_after),
            seconds.map(|n| RetryAfter::Delay(DelaySeconds::new(n)))
        );
    }
    result.ok().and_then(|meta| {
        assert!(meta.requests().is_none() && meta.tokens().is_none());
        meta.retry_after()
    })
}

pub fn exercise(data: &[u8]) -> bool {
    totals(data);
    quota(data);
    retry_after(data);
    if let Ok(reset) = ResetDuration::parse(data) {
        let canonical = format!("{}ms", reset.milliseconds());
        assert_eq!(ResetDuration::parse(canonical.as_bytes()), Ok(reset));
    }
    let accepted = cursor(data);
    if let [digit @ b'0'..=b'8'] = data {
        let total = digit - b'0';
        assert!(accepted);
        return numbered(total, &[], false);
    }
    let first = data.first().copied().unwrap_or_default();
    let total = data.last().copied().unwrap_or_default() % 9;
    // Two-bit counts for pages one and two, with a separate total-drift bit.
    let counts = [first % 4, (first >> 3) % 4];
    numbered(total, &counts, first & 4 != 0);
    accepted
}

#[test]
fn numbered_outcomes_and_progress_are_exact() {
    for total in 0..=8 {
        for entries in 0..=4 {
            assert_eq!(numbered(total, &[entries], false), entries == total.min(2));
        }
        if total > 2 {
            for entries in 0..=4 {
                assert!(!numbered(total, &[2, entries], true));
                assert_eq!(
                    numbered(total, &[2, entries], false),
                    entries == (total - 2).min(2)
                );
            }
        }
        if total > 4 {
            assert!(!numbered(total, &[2, 2, 0], false));
        }
        if total > 6 {
            assert!(!numbered(total, &[2, 2, 2, 0], false));
        }
    }
}

#[test]
fn named_headers_are_not_cursor_verdicts() {
    let seconds = include_bytes!("../../seeds/scaleway_pages/numbered.seed");
    let date = include_bytes!("../../seeds/scaleway_pages/retry.seed");
    let seconds = seconds.strip_suffix(b"\n").expect("text fixture");
    assert_eq!(seconds, b"3");
    assert_eq!(
        retry_after(seconds),
        Some(RetryAfter::Delay(DelaySeconds::new(3)))
    );
    assert!(matches!(
        retry_after(date.strip_suffix(b"\n").expect("text fixture")),
        Some(RetryAfter::HttpDate(date)) if date.epoch_seconds() == 784_111_777
    ));
    let reset = include_str!("../../seeds/scaleway_pages/reset.seed");
    let deadline = include_str!("../../seeds/scaleway_pages/deadline.seed");
    let overflow = include_str!("../../seeds/scaleway_pages/overflow.seed");
    for (input, expected) in [
        (reset, Some(1007)),
        (deadline, Some(60001)),
        (overflow, None),
    ] {
        assert_eq!(
            ResetDuration::parse(input.trim_end().as_bytes())
                .ok()
                .map(ResetDuration::milliseconds),
            expected
        );
    }
}
