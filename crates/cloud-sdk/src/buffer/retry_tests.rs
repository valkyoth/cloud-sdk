use super::{
    SnapshotEncoder, encode_snapshot_bounded, write_query_pair, write_query_u64, write_str,
};

#[test]
fn query_pairs_can_be_retried_after_any_short_buffer() {
    for (prefix, number, expected) in [
        ("", false, "name%2B=a%20b%26c"),
        ("", true, "name%2B=18446744073709551615"),
        ("p=1", false, "p=1&name%2B=a%20b%26c"),
        ("p=1", true, "p=1&name%2B=18446744073709551615"),
    ] {
        let mut output = [0xa5; 48];
        let mut len = 0;
        let mut first = prefix.is_empty();
        assert_eq!(write_str(&mut output, &mut len, prefix, ()), Ok(()));
        let original = output;
        for capacity in prefix.len()..=expected.len() {
            let Some(buffer) = output.get_mut(..capacity) else {
                unreachable!()
            };
            let result = if number {
                write_query_u64(buffer, &mut len, &mut first, "name+", u64::MAX, ())
            } else {
                write_query_pair(buffer, &mut len, &mut first, "name+", "a b&c", ())
            };
            if capacity < expected.len() {
                assert_eq!(result, Err(()));
                assert_eq!(first, prefix.is_empty());
                assert_eq!(len, prefix.len());
                assert_eq!(output, original);
            } else {
                assert_eq!(result, Ok(()));
                assert!(!first);
                assert_eq!(len, expected.len());
                assert_eq!(output.get(..len), Some(expected.as_bytes()));
            }
        }
    }
}

#[test]
fn bounded_component_fallback_does_not_keep_a_partial_escape() {
    type Component = fn(&mut SnapshotEncoder<'_, ()>) -> Result<(), ()>;
    let cases: [(Component, &str); 5] = [
        (|out| out.json_string("a\n"), "\"a\\n\""),
        (|out| out.json_string_escaped("ab\n"), "ab\\n"),
        (|out| out.json_string("\0"), "\"\\u0000\""),
        (|out| out.percent_encoded("a&"), "a%26"),
        (|out| out.form_component("a &"), "a+%26"),
    ];
    for (write, encoded) in cases {
        for cap in 1..=encoded.len() {
            let mut output = [0xa5; 12];
            let result = encode_snapshot_bounded(write, &mut output, cap, (), |write, encoder| {
                write(encoder).or_else(|_| encoder.u64(0))
            });
            let expected = if cap < encoded.len() { "0" } else { encoded };
            assert_eq!(result, Ok(expected.len()), "{encoded} at cap {cap}");
            let (prefix, tail) = output.split_at(expected.len());
            assert_eq!(prefix, expected.as_bytes());
            assert!(tail.iter().all(|&byte| byte == 0xa5));
        }
    }
}

#[test]
fn bounded_query_can_fall_back_to_a_shorter_pair() {
    for number in [false, true] {
        let mut output = [0xa5; 12];
        let result = encode_snapshot_bounded(number, &mut output, 7, (), |number, encoder| {
            let mut first = true;
            encoder.query_pair(&mut first, "q", "a")?;
            let attempt = if number {
                encoder.query_u64(&mut first, "n", 10)
            } else {
                encoder.query_pair(&mut first, "n", "1+")
            };
            attempt.or_else(|_| encoder.query_u64(&mut first, "n", 1))
        });
        assert_eq!(result, Ok(7));
        assert_eq!(output.get(..7), Some(b"q=a&n=1".as_slice()));
        assert_eq!(output.get(7..), Some([0xa5; 5].as_slice()));
    }
}
