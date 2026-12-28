use super::*;

const UP: Matcher<'static> = Matcher::equal("__name__", "up");
const JOB: Matcher<'static> = Matcher::equal("job", "edge");

fn rejected(queries: &[Query<'_>], bounds: Bounds, expected: Error) -> Test {
    let mut storage = [3; 256];
    assert_eq!(
        Prepared::new(source()?, queries, bounds, &mut storage).err(),
        Some(expected)
    );
    assert_eq!(storage, [0; 256]);
    Ok(())
}

#[test]
fn canonical_literal_selector_profile() -> Test {
    for matchers in [
        &[][..],
        &[JOB],
        &[Matcher::not_equal("__name__", "up")],
        &[UP, UP],
        &[JOB, UP],
        &[UP, JOB, JOB],
        &[Matcher::equal("__name__", "")],
        &[Matcher::equal("__name__", "9up")],
        &[UP, Matcher::equal("z", "line\nbreak")],
        &[UP, Matcher::equal("j.ob", "foo")],
        &[UP, Matcher::equal("0bad", "foo")],
        &[Matcher::equal("__name__", "{job=~\".*\"}")],
    ] {
        rejected(
            &[Query {
                start_ms: 1,
                end_ms: 2,
                matchers,
            }],
            bounds(),
            Error::Label,
        )?;
    }
    let long_value = "x".repeat(1025);
    let long_name = "z".repeat(129);
    for matchers in [
        &[UP, Matcher::equal("z", &long_value)][..],
        &[UP, Matcher::equal(&long_name, "value")],
        &[UP; 65],
    ] {
        rejected(
            &[Query {
                start_ms: 1,
                end_ms: 2,
                matchers,
            }],
            bounds(),
            Error::Limit,
        )?;
    }
    let name = "a".repeat(128);
    let value = "x".repeat(1024);
    let matchers = [
        Matcher::equal("__name__", ":job:ratio"),
        Matcher::not_equal(&name, &value),
    ];
    let batch = [Query {
        start_ms: i64::MAX,
        end_ms: i64::MAX,
        matchers: &matchers,
    }];
    let mut buf = [0; 2048];
    let prepared = Prepared::new(source()?, &batch, bounds(), &mut buf)?;
    assert!(prepared.body_len() < 1024);
    drop(prepared);
    assert_eq!(buf, [0; 2048]);
    rejected(
        &batch,
        Bounds {
            request_bytes: 200,
            ..bounds()
        },
        Error::Limit,
    )?;
    Ok(())
}

#[test]
fn exact_request_and_time_limits_including_aggregate_span() -> Test {
    let one = Query {
        start_ms: 0,
        end_ms: 1000,
        matchers: &[UP],
    };
    let two = Query {
        start_ms: 1,
        end_ms: 2,
        matchers: &[UP],
    };
    let b = Bounds {
        span_seconds: 1,
        ..bounds()
    };
    rejected(&[], b, Error::Invalid)?;
    rejected(&[two, two], b, Error::Invalid)?;
    rejected(&[two; 17], b, Error::Limit)?;
    rejected(&[one, two], b, Error::Limit)?;
    rejected(
        &[Query {
            start_ms: -1,
            ..one
        }],
        b,
        Error::Invalid,
    )?;
    rejected(
        &[Query {
            start_ms: i64::MAX,
            ..one
        }],
        b,
        Error::Invalid,
    )?;
    rejected(
        &[Query {
            end_ms: i64::MAX,
            ..one
        }],
        b,
        Error::Limit,
    )?;
    rejected(&[one], Bounds { points: 0, ..b }, Error::Limit)?;
    rejected(
        &[one],
        Bounds {
            request_bytes: 262_145,
            ..b
        },
        Error::Limit,
    )?;
    rejected(
        &[one],
        Bounds {
            response_bytes: 8_388_609,
            ..b
        },
        Error::Limit,
    )?;
    assert!(Prepared::new(source()?, &[one], b, &mut [0; 64]).is_ok());
    let bytes = POST.len().saturating_add("/prometheus/api/v1/read".len());
    rejected(
        QUERIES,
        Bounds {
            request_bytes: bytes.saturating_sub(1),
            ..b
        },
        Error::Limit,
    )?;
    let exact = Bounds {
        request_bytes: bytes,
        ..b
    };
    let mut storage = [0; POST.len()];
    let request = Prepared::new(source()?, QUERIES, exact, &mut storage)?;
    assert_eq!(request.body_len(), POST.len());
    drop(request);
    let mut short = [7; 26];
    assert_eq!(
        Prepared::new(source()?, QUERIES, exact, &mut short).err(),
        Some(Error::Limit)
    );
    assert_eq!(short, [0; 26]);
    Ok(())
}
