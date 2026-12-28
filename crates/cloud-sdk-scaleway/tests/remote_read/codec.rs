use super::*;
use pacn::snappy::{SnappyError, compress_block};

const NAME: &[u8] = b"\x0a\x0e\x0a\x08__name__\x12\x02up";
const FIRST: &[u8] = b"\x12\x02\x10\x01";
const SECOND: &[u8] = b"\x12\x02\x10\x02";
const JOB: &[u8] = b"\x0a\x08\x0a\x03job\x12\x01x";

fn message(tag: u8, data: &[u8]) -> Vec<u8> {
    let mut result = vec![tag];
    prost::encoding::encode_varint(data.len() as u64, &mut result);
    result.extend_from_slice(data);
    result
}

fn result(data: &[u8]) -> Vec<u8> {
    message(10, &message(10, data))
}

fn compressed(bytes: &[u8]) -> Test<Vec<u8>> {
    let mut buf = vec![0; bytes.len().saturating_mul(2).saturating_add(64)];
    let len = compress_block(bytes, &mut buf).map_err(|_| "fixture compression")?;
    buf.truncate(len);
    Ok(buf)
}

fn reject(proto: &[u8], error: Error) -> Test {
    let block = compressed(proto)?;
    let result = prepare(&mut [0; 64])?.decode_block(&block);
    assert_eq!(result.err(), Some(error), "{proto:?}");
    Ok(())
}

#[test]
fn snappy_one_block_exact_nonempty_size_and_offsets() -> Test {
    use SnappyError::*;
    let tails = [REPLY, b"\x00"].concat();
    let padded = [
        b"\xa1\x00".as_slice(),
        REPLY.get(1..).ok_or("short fixture")?,
    ]
    .concat();
    for (input, expected) in [
        (b"".as_slice(), Error::BlockLength),
        (b"\x00", Error::BlockLength),
        (b"\x80", Error::BlockLength),
        (b"\xff\xff\xff\xff\x10", Error::BlockLength),
        (&padded, Error::BlockLength),
        (b"\xff\xff\xff\xff\x0f", Error::Limit),
        (b"\xff\x06\x00\x00sNaPpY", Error::BlockLength),
        (b"\x80\x20\x00\x0a", Error::BlockLength),
        (b"\x01\xfc\xff\xff\xff\xff", Error::Snappy(LengthMismatch)),
        (b"\x01\x04\x00\x00", Error::Snappy(LengthMismatch)),
        (b"\x01\x02\x00\x00", Error::Snappy(InvalidOffset)),
        (b"\x04\x01\x01", Error::Snappy(InvalidOffset)),
        (b"\x01\x03\xff\xff\xff\xff", Error::Snappy(InvalidOffset)),
        (b"\x02\x00\x0a\x02\x00\x00", Error::Snappy(InvalidOffset)),
        (b"\x02\x04\x0a", Error::Snappy(InputTruncated)),
        (&tails, Error::Snappy(TrailingData)),
    ] {
        let mut storage = [3; 100];
        let result = prepare(&mut storage)?.decode_block(input);
        assert_eq!(result.err(), Some(expected), "{input:?}");
        assert_eq!(storage, [0; 100]);
    }
    for end in 0..REPLY.len() {
        let prefix = REPLY.get(..end).ok_or("fixture")?;
        assert!(prepare(&mut [0; 64])?.decode_block(prefix).is_err());
    }
    Ok(())
}

#[test]
fn reject_invalid_protobuf_lengths_keys_and_singular_fields() -> Test {
    for invalid in [
        b"\x00".as_slice(),
        b"\x0b\x0c",
        b"\x08\x00",
        b"\x0f",
        b"\x0a\x80\x00",
        b"\x8a\x00\x00",
        b"\x0a\x05\x0a\x01",
        b"\x0a\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
        b"\x0a\x02\x0a\x01",
        b"\x0a\x00\xff",
    ] {
        reject(invalid, Error::Protobuf)?;
    }
    for bad in [
        b"\x0a\x06\x0a\x01k\x0a\x01x".as_slice(),
        b"\x0a\x09\x0a\x01k\x12\x01a\x12\x01b",
        b"\x0a\x03\x0a\x01\xff",
        b"\x12\x03\x10\x81\x00",
        b"\x12\x04\x10\x01\x10\x02",
        b"\x12\x02\x08\x01",
        b"\x12\x03\x09\x00\x00",
        b"\x12\x0b\x10\xff\xff\xff\xff\xff\xff\xff\xff\xff\x02",
        b"\x12\x12\x09abcdefgh\x09abcdefgh",
    ] {
        reject(&result(&[NAME, bad, FIRST].concat()), Error::Protobuf)?;
    }
    for unknown in [
        b"\x1a\x00".as_slice(),
        b"\x22\x00",
        b"\x2a\x00",
        b"\x12\x02\x18\x01",
    ] {
        reject(
            &result(&[NAME, FIRST, unknown].concat()),
            Error::Unsupported,
        )?;
    }
    reject(b"\x12\x00", Error::Unsupported)?;
    reject(b"\x0a\x02\x12\x00", Error::Unsupported)?;
    Ok(())
}

#[test]
fn require_sorted_unique_labels_strict_time_and_scalar_series() -> Test {
    for invalid in [
        &[FIRST][..],
        &[JOB, FIRST],
        &[NAME, NAME, FIRST],
        &[JOB, NAME, FIRST],
        &[NAME, JOB, JOB, FIRST],
        &[NAME, b"\x0a\x03\x0a\x01a", FIRST],
        &[NAME, b"\x0a\x05\x0a\x01a\x12\x00", FIRST],
        &[NAME, b"\x0a\x03\x0a\x011", FIRST],
        &[NAME, b"\x0a\x06\x0a\x01a\x12\x01\n", FIRST],
        &[b"\x0a\x0a\x0a\x08__name__", FIRST],
    ] {
        reject(&result(&invalid.concat()), Error::Label)?;
    }
    for invalid in [
        &[NAME][..],
        &[NAME, b"\x12\x00"],
        &[NAME, b"\x12\x02\x10\x03"],
        &[
            NAME,
            b"\x12\x0b\x10\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
        ],
        &[NAME, FIRST, FIRST],
        &[NAME, SECOND, FIRST],
    ] {
        reject(&result(&invalid.concat()), Error::Sample)?;
    }
    let one = message(10, &[NAME, FIRST].concat());
    reject(&message(10, &one.repeat(2)), Error::Correlation)?;
    reject(
        &result(&[b"\x0a\x0e\x0a\x08__name__\x12\x02xx", FIRST].concat()),
        Error::Correlation,
    )?;
    reject(b"\x0a\x00\x0a\x00", Error::Correlation)?;
    let miss = prepare(&mut [0; 64])?.decode_block(b"\x02\x04\x0a\x00")?;
    assert!(
        miss.results()
            .first()
            .is_some_and(|r| r.series().is_empty())
    );
    Ok(())
}

fn decode(q: &[Query<'_>], b: Bounds, proto: &[u8]) -> Test<Result<Response, Error>> {
    let block = compressed(proto)?;
    let mut storage = [0; 512];
    let prepared = Prepared::new(source()?, q, b, &mut storage)?;
    Ok(prepared.decode_block(&block))
}

#[test]
fn batch_correlates_each_result_and_spends_global_limits() -> Test {
    let present = [
        Matcher::equal("__name__", "up"),
        Matcher::not_equal("job", ""),
    ];
    let absent = [Matcher::equal("__name__", "up"), Matcher::equal("job", "")];
    let q = [
        Query {
            start_ms: 1,
            end_ms: 2,
            matchers: &present,
        },
        Query {
            start_ms: 1,
            end_ms: 2,
            matchers: &absent,
        },
    ];
    let a = result(&[NAME, JOB, FIRST, SECOND].concat());
    let b = result(&[NAME, FIRST].concat());
    let complete = [a.as_slice(), b.as_slice()].concat();
    let exact = Bounds {
        items: 2,
        points: 3,
        ..bounds()
    };
    let reply = decode(&q, exact, &complete)??;
    let [first, second] = reply.results() else {
        return Err("result count".into());
    };
    let [one] = first.series() else {
        return Err("first result".into());
    };
    assert_eq!(one.labels().len(), 2);
    assert_eq!(one.samples().len(), 2);
    assert_eq!(second.series().len(), 1);
    assert_eq!(decode(&q, exact, &a)?.err(), Some(Error::Correlation));
    assert_eq!(
        decode(&q, exact, &[&b[..], &a[..]].concat())?.err(),
        Some(Error::Correlation)
    );
    assert_eq!(decode(&q, exact, &a.repeat(2))?.err(), Some(Error::Limit));
    assert_eq!(
        decode(&q, bounds(), &a.repeat(2))?.err(),
        Some(Error::Correlation)
    );
    for short in [Bounds { items: 1, ..exact }, Bounds { points: 2, ..exact }] {
        assert_eq!(decode(&q, short, &complete)?.err(), Some(Error::Limit));
    }
    let too_many = result(&[NAME, JOB.repeat(64).as_slice(), FIRST].concat());
    reject(&too_many, Error::Limit)?;
    Ok(())
}

#[test]
fn proto3_omitted_zeros_and_all_double_bits_survive() -> Test {
    let q = [Query {
        start_ms: 0,
        end_ms: 1,
        matchers: &[Matcher::equal("__name__", "up")],
    }];
    for bits in [
        0x7ff0_0000_0000_0002u64,
        f64::INFINITY.to_bits(),
        f64::NEG_INFINITY.to_bits(),
        (-0.0f64).to_bits(),
        1,
    ] {
        let sample = [b"\x12\x0b\x09".as_slice(), &bits.to_le_bytes(), b"\x10\x01"].concat();
        let proto = result(&[NAME, b"\x12\x00", sample.as_slice()].concat());
        let reply = decode(&q, bounds(), &proto)??;
        let series = reply
            .results()
            .first()
            .and_then(|r| r.series().first())
            .ok_or("missing series")?;
        let [zero, value] = series.samples() else {
            return Err("missing data".into());
        };
        assert_eq!(zero.timestamp_ms(), 0);
        assert_eq!(zero.value().to_bits(), 0);
        assert_eq!(value.timestamp_ms(), 1);
        assert_eq!(value.value().to_bits(), bits);
    }
    Ok(())
}

#[test]
fn independent_compressed_and_inflated_caps() -> Test {
    let cap = |n| Bounds {
        response_bytes: n,
        ..bounds()
    };
    let exact =
        Prepared::new(source()?, QUERIES, cap(REPLY.len()), &mut [0; 64])?.decode_block(REPLY)?;
    check(&exact)?;
    let short = Prepared::new(source()?, QUERIES, cap(34), &mut [0; 64])?.decode_block(REPLY);
    assert_eq!(short.err(), Some(Error::Limit));
    let value = message(18, &[b'x'; 1024]);
    let extra = message(10, &[b"\x0a\x01a".as_slice(), &value].concat());
    let large = result(&[NAME, extra.as_slice(), FIRST].concat());
    assert!(compressed(&large)?.len() < 128);
    assert_eq!(decode(QUERIES, cap(128), &large)?.err(), Some(Error::Limit));
    let response = decode(QUERIES, cap(large.len()), &large)??;
    assert_eq!(response.results().len(), 1);
    let oversize = message(18, &[b'x'; 1025]);
    let bad = message(10, &[b"\x0a\x01a".as_slice(), &oversize].concat());
    reject(
        &result(&[NAME, bad.as_slice(), FIRST].concat()),
        Error::Limit,
    )?;
    Ok(())
}

#[test]
fn malformed_last_result_never_returns_a_partial_batch() -> Test {
    let metric = [Matcher::equal("__name__", "up")];
    let queries = [
        Query {
            start_ms: 1,
            end_ms: 1,
            matchers: &metric,
        },
        Query {
            start_ms: 2,
            end_ms: 2,
            matchers: &metric,
        },
    ];
    let prefix = result(&[NAME, FIRST].concat());
    let last = result(&[NAME, SECOND, b"\x12\x01\x09"].concat());
    let proto = [prefix, last].concat();
    assert_eq!(
        decode(&queries, bounds(), &proto)?.err(),
        Some(Error::Protobuf)
    );
    Ok(())
}
