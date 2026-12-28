//! Public non-JSON scalar and response-policy fixtures.

use cloud_sdk_scaleway::wire::{
    CodecError, Variant, empty_response,
    scalar::{Duration, Money, Timestamp, encode_i64, encode_u64, parse_i64, parse_u64},
};

#[test]
fn exact_decimal_integers_round_trip_without_floats() -> Result<(), CodecError> {
    for number in [0_i64, -1, 9_007_199_254_740_993, i64::MAX, i64::MIN] {
        let wire = encode_i64(number)?;
        assert_eq!(parse_i64(wire.as_str())?, number);
        assert_eq!(wire.as_str(), number.to_string());
    }
    assert_eq!(parse_u64("18446744073709551615")?, u64::MAX);
    assert_eq!(encode_u64(u64::MAX)?.as_str(), "18446744073709551615");
    assert_eq!(parse_u64("1844674407370955161500e-2")?, u64::MAX);
    assert_eq!(parse_i64("-9.223372036854775808E+18")?, i64::MIN);
    assert_eq!(parse_i64("1.000")?, 1);
    assert_eq!(parse_i64("0.0012300e+5")?, 123);
    assert_eq!(parse_i64("0e2147483647")?, 0);
    for value in [
        "",
        "+1",
        " 1",
        "01",
        ".1",
        "1.",
        "1e",
        "1.5",
        "1.01e1",
        "1e2147483647",
        "1e-2147483648",
        "++2",
        "1e1.0",
        "NaN",
        "1_000",
        "9223372036854775808",
        "-9223372036854775809",
    ] {
        assert_eq!(parse_i64(value), Err(CodecError::InvalidInteger));
    }
    assert_eq!(parse_u64("-0"), Err(CodecError::InvalidInteger));
    assert_eq!(
        parse_u64("18446744073709551616"),
        Err(CodecError::InvalidInteger)
    );
    assert_eq!(parse_u64(&"1".repeat(65)), Err(CodecError::Limit));
    Ok(())
}

#[test]
fn money_sign_currency_and_fraction() -> Result<(), CodecError> {
    let money = Money::parse("EUR", "-9007199254740993", -5)?;
    assert_eq!(money.currency_code(), "EUR");
    assert_eq!(money.units(), -9_007_199_254_740_993);
    assert_eq!(money.nanos(), -5);
    assert!(!format!("{money:?}").contains("9007"));
    for nanos in [-999_999_999, 0, 999_999_999] {
        assert_eq!(Money::new("USD", 0, nanos)?.nanos(), nanos);
    }
    for (units, nanos) in [(1, -1), (-1, 1), (0, i32::MIN), (0, 1_000_000_000)] {
        assert_eq!(
            Money::new("EUR", units, nanos),
            Err(CodecError::InvalidMoney)
        );
    }
    for code in ["eur", "EU", "U D", "000", "EURO", "\u{20ac}"] {
        assert_eq!(Money::new(code, 1, 0), Err(CodecError::InvalidMoney));
    }
    Ok(())
}

#[test]
fn signed_durations_are_not_rounded() -> Result<(), CodecError> {
    for (wire, sec, nanos, canonical) in [
        ("-0s", 0, 0, "0s"),
        ("-0.1s", 0, -100_000_000, "-0.100s"),
        ("12.007200s", 12, 7_200_000, "12.007200s"),
        ("-1.000000001s", -1, -1, "-1.000000001s"),
        (
            "315576000000.999999999s",
            315_576_000_000,
            999_999_999,
            "315576000000.999999999s",
        ),
        (
            "-315576000000.999999999s",
            -315_576_000_000,
            -999_999_999,
            "-315576000000.999999999s",
        ),
    ] {
        let duration = Duration::parse(wire)?;
        assert_eq!((duration.seconds(), duration.nanos()), (sec, nanos));
        assert_eq!(duration.encode()?.as_str(), canonical);
        assert_eq!(Duration::parse(canonical)?, duration);
    }
    for value in [
        "1",
        "1S",
        "+1s",
        ".5s",
        "1.s",
        "1.1234567890s",
        "-315576000001s",
        "01s",
        "1ss",
        "1e2s",
        "1.-5s",
        "1.2.3s",
        "s",
        " 1s",
    ] {
        assert_eq!(Duration::parse(value), Err(CodecError::InvalidDuration));
    }
    assert!(Duration::new(-1, 1).is_err());
    assert!(Duration::new(1, -1).is_err());
    assert!(Duration::new(0, -1_000_000_000).is_err());
    Ok(())
}

#[test]
fn utc_offsets_and_gregorian_boundaries() -> Result<(), CodecError> {
    for (source, seconds, nanos, utc) in [
        (
            "0001-01-01T00:00:00Z",
            -62_135_596_800,
            0,
            "0001-01-01T00:00:00Z",
        ),
        (
            "1970-01-01T00:59:59.5+01:00",
            -1,
            500_000_000,
            "1969-12-31T23:59:59.500Z",
        ),
        ("1969-12-31T16:00:00-08:00", 0, 0, "1970-01-01T00:00:00Z"),
        (
            "2000-03-01T00:00:00.000123+00:01",
            951_868_740,
            123_000,
            "2000-02-29T23:59:00.000123Z",
        ),
        (
            "9999-12-31T23:59:59.999999999Z",
            253_402_300_799,
            999_999_999,
            "9999-12-31T23:59:59.999999999Z",
        ),
    ] {
        let stamp = Timestamp::parse(source)?;
        assert_eq!((stamp.seconds(), stamp.nanos()), (seconds, nanos));
        assert_eq!(Timestamp::new(seconds, nanos)?.encode()?.as_str(), utc);
        assert_eq!(Timestamp::parse(utc)?, stamp);
    }
    for bad in [
        "0000-01-01T00:00:00Z",
        "1900-02-29T00:00:00Z",
        "2024-02-30T00:00:00Z",
        "2024-01-01T00:00:60Z",
        "2024-01-01T24:00:00Z",
        "2024-01-01T00:00:00.1234567890Z",
        "0001-01-01T00:00:00+00:01",
        "9999-12-31T23:59:59-00:01",
        "2000-01-01T00:00:00+24:00",
        "2000-01-01T00:00:00-00:60",
        "2000-01-01T00:00:00",
        "2000-01-01T00:00:00Z\n",
        "2000-01-01T00:00:00\u{20ac}",
    ] {
        assert_eq!(Timestamp::parse(bad), Err(CodecError::InvalidTimestamp));
    }
    assert!(Timestamp::new(0, 1_000_000_000).is_err());
    Ok(())
}

#[test]
fn response_policy_is_exact_and_unknowns_stay_unknown() -> Result<(), CodecError> {
    empty_response(b"")?;
    for body in [b" ".as_slice(), b"\0", b"null", b"{}"] {
        assert_eq!(empty_response(body), Err(CodecError::UnexpectedBody));
    }
    let known = &[("ready", true), ("failed", false)];
    assert_eq!(Variant::parse("ready", known, 5)?, Variant::Known(true));
    let unknown = Variant::parse("Ready", known, 5)?;
    assert_eq!(unknown, Variant::Unknown("Ready"));
    assert!(!format!("{unknown:?}").contains("Ready"));
    assert_eq!(
        Variant::parse("ready ", known, 10),
        Err(CodecError::InvalidVariant)
    );
    assert_eq!(Variant::parse("ready", known, 4), Err(CodecError::Limit));
    assert_eq!(
        Variant::parse("a", &[("a", 1), ("a", 2)], 1),
        Err(CodecError::Duplicate)
    );
    Ok(())
}
