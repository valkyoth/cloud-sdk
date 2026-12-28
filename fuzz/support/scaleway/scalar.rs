//! Exact protobuf scalars. Never use floating point as the integer oracle.
use cloud_sdk_scaleway::wire::scalar::*;

pub fn exercise(data: &[u8]) -> bool {
    let Ok(s) = core::str::from_utf8(data) else {
        return false;
    };
    let mut accepted = false;
    let signed = parse_i64(s).ok();
    let unsigned = parse_u64(s).ok();
    assert_eq!(
        parse_i32(s).ok(),
        signed.and_then(|v| i32::try_from(v).ok())
    );
    assert_eq!(
        parse_u32(s).ok(),
        unsigned.and_then(|v| u32::try_from(v).ok())
    );
    if let Some(v) = signed {
        let canon = encode_i64(v).expect("i64 fits");
        assert_eq!(canon.as_str(), v.to_string());
        assert_eq!(parse_i64(canon.as_str()), Ok(v));
        if !s.contains(['.', 'e', 'E']) {
            assert_eq!(s.parse::<i64>(), Ok(v));
        }
        accepted = true;
    }
    if let Some(v) = unsigned {
        let canon = encode_u64(v).expect("u64 fits");
        assert_eq!(canon.as_str(), v.to_string());
        assert_eq!(parse_u64(canon.as_str()), Ok(v));
        assert_eq!(signed, i64::try_from(v).ok());
        assert!(!s.starts_with('-'));
        accepted = true;
    }
    if let Ok(t) = Timestamp::parse(s) {
        let encoded = t.encode().expect("bounded UTC time");
        assert!(encoded.as_str().ends_with('Z'));
        assert_eq!(Timestamp::new(t.seconds(), t.nanos()), Ok(t));
        assert_eq!(Timestamp::parse(encoded.as_str()), Ok(t));
        accepted = true;
    }
    if let Ok(d) = Duration::parse(s) {
        let encoded = d.encode().expect("bounded duration");
        assert_eq!(Duration::new(d.seconds(), d.nanos()), Ok(d));
        assert_eq!(Duration::parse(encoded.as_str()), Ok(d));
        accepted = true;
    }
    if let Some((code, rest)) = s.split_once(',')
        && let Some((units, nanos)) = rest.split_once(',')
        && let Ok(n) = nanos.parse::<i32>()
        && let Ok(m) = Money::parse(code, units, n)
    {
        assert_eq!(m.currency_code(), code);
        assert!(code.len() == 3 && code.bytes().all(|c| c.is_ascii_uppercase()));
        assert_eq!(parse_i64(units), Ok(m.units()));
        assert_eq!(m.nanos(), n);
        assert!(n.unsigned_abs() < 1_000_000_000);
        assert!(m.units() == 0 || n == 0 || m.units().is_negative() == n.is_negative());
        accepted = true;
    }
    accepted
}
