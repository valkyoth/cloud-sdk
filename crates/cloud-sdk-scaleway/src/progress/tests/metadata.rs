use super::*;

fn metadata(fields: &[(&str, &[u8])]) -> Result<RateMetadata<'static>, ProgressError> {
    let mut storage = [0; 1024];
    let mut headers = ResponseHeaders::new(&mut storage);
    for (name, value) in fields {
        push(&mut headers, name, value);
    }
    RateMetadata::from_headers(
        rate_scope(),
        RateHeaders::Generative,
        &headers,
        WallClockTimestamp::new(0),
    )
}

#[test]
fn malformed_conflicting_or_repeated_totals_and_link_headers_fail_closed() {
    let mut storage = [0; 200];
    for bad in [
        b"".as_slice(),
        b"+2",
        b"2 ",
        b"2,2",
        b"2.0",
        b"18446744073709551616",
    ] {
        let mut headers = ResponseHeaders::new(&mut storage);
        push(&mut headers, "X-Total-Count", bad);
        assert_eq!(
            PageObservation::new(scope(), 1, 10, Some(2), &headers).err(),
            Some(ProgressError::InvalidHeader)
        );
    }
    {
        let mut headers = ResponseHeaders::new(&mut storage);
        push(&mut headers, "x-total-count", b"3");
        assert_eq!(
            headers.try_push("X-Total-Count", b"3", HeaderSensitivity::Public),
            Err(HeaderError::DuplicateName)
        );
        assert_eq!(
            PageObservation::new(scope(), 1, 10, Some(2), &headers).err(),
            Some(ProgressError::UnexpectedTotal)
        );
        assert_eq!(
            PageObservation::new(scope(), 1, 0, None, &headers).err(),
            Some(ProgressError::ByteBudget)
        );
    }
    for name in ["Link", "LOCATION"] {
        let mut headers = ResponseHeaders::new(&mut storage);
        push(
            &mut headers,
            name,
            b"<https://other.invalid/?token=test>; rel=next",
        );
        assert_eq!(
            PageObservation::new(scope(), 1, 10, None, &headers).err(),
            Some(ProgressError::UnexpectedLink)
        );
    }
}

#[test]
fn reset_precision_and_overflow_are_explicit() -> Result<(), ProgressError> {
    for (input, ms) in [
        (b"0ms".as_slice(), 0),
        (b"35ms", 35),
        (b"1s", 1000),
        (b"2.5s", 2500),
        (b"0.03s", 30),
        (b"1.007s", 1007),
        (b"18446744073709551.615s", u64::MAX),
    ] {
        assert_eq!(ResetDuration::parse(input)?.milliseconds(), ms);
    }
    for bad in [
        b"".as_slice(),
        b"12",
        b"-1ms",
        b"+2s",
        b".5s",
        b"0.s",
        b"1.2345s",
        b"1.2.3s",
        b"1.5ms",
        b"1s2ms",
        b"1e2s",
        b"18446744073709551.616s",
        b"18446744073709551616ms",
        b"99999999999999999s",
    ] {
        assert_eq!(ResetDuration::parse(bad), Err(ProgressError::InvalidHeader));
    }
    Ok(())
}

#[test]
fn valid_buckets_preserve_exact_times_and_ceil_only_for_the_core_view() -> Result<(), ProgressError>
{
    let metadata = metadata(&[
        ("X-Ratelimit-Limit-Requests", b"600"),
        ("x-ratelimit-remaining-requests", b"0"),
        ("x-ratelimit-reset-requests", b"250ms"),
        ("x-ratelimit-limit-tokens", b"1000000"),
        ("x-ratelimit-remaining-tokens", b"999976"),
        ("x-ratelimit-reset-tokens", b"35ms"),
        ("Retry-After", b"2"),
    ])?;
    let requests = pending(metadata.requests());
    assert_eq!(
        (
            requests.limit(),
            requests.remaining(),
            requests.reset().milliseconds()
        ),
        (600, 0, 250)
    );
    let tokens = pending(metadata.tokens());
    assert_eq!(
        (
            tokens.limit(),
            tokens.remaining(),
            tokens.reset().milliseconds()
        ),
        (1000000, 999976, 35)
    );
    assert_eq!(
        metadata.retry_after(),
        Some(RetryAfter::Delay(DelaySeconds::new(2)))
    );
    let quotas = metadata.to_quota_buckets()?;
    assert_eq!(quotas.len(), 2);
    for quota in quotas.iter() {
        assert_eq!(quota.reset(), QuotaReset::After(DelaySeconds::new(1)));
    }
    assert_eq!(RateHeaders::Generative.names().len(), 7);
    assert_eq!(RateHeaders::RetryAfterOnly.names(), &["retry-after"]);
    Ok(())
}

#[test]
fn malformed_admitted_buckets_and_retry_after_are_not_ignored() -> Result<(), ProgressError> {
    let limit = "x-ratelimit-limit-requests";
    let remaining = "x-ratelimit-remaining-requests";
    let reset = "x-ratelimit-reset-requests";
    assert!(metadata(&[])?.to_quota_buckets()?.is_empty());
    for fields in [
        [(limit, b"1".as_slice()), (remaining, b"0".as_slice())],
        [(limit, b"1"), (reset, b"5ms")],
        [(remaining, b"0"), (reset, b"5ms")],
    ] {
        assert_eq!(metadata(&fields).err(), Some(ProgressError::InvalidHeader));
    }
    for (cap, left, expected) in [
        (b"0", b"0", QuotaError::LimitZero),
        (b"1", b"2", QuotaError::RemainingExceedsLimit),
    ] {
        assert_eq!(
            metadata(&[(limit, cap), (remaining, left), (reset, b"1s")]).err(),
            Some(ProgressError::Quota(expected))
        );
    }
    for (value, error) in [
        (
            b"18446744073709551616".as_slice(),
            RetryAfterError::Overflow,
        ),
        (b"", RetryAfterError::Empty),
        (b"1, 2", RetryAfterError::InvalidSyntax),
    ] {
        assert_eq!(
            metadata(&[("Retry-After", value)]).err(),
            Some(ProgressError::RetryAfter(error))
        );
    }
    let mut storage = [0; 128];
    let mut headers = ResponseHeaders::new(&mut storage);
    push(&mut headers, limit, b"1");
    let standard = RateMetadata::from_headers(
        rate_scope(),
        RateHeaders::RetryAfterOnly,
        &headers,
        WallClockTimestamp::new(0),
    )?;
    assert!(standard.requests().is_none());
    Ok(())
}
