use super::*;
use alloc::string::ToString as _;

#[test]
fn no_precompressed_input_or_unbounded_expansion() {
    let line = "x".repeat(MAX_LINE_BYTES);
    let json = format!(r#"{{"streams":[{{"stream":{{"job":"a"}},"values":[["1","{line}"]]}}]}}"#);
    let profile = Format::LokiJson(Compression::Gzip);
    let gzip = valid(parse(profile, json.as_bytes()));
    assert!(gzip.wire_len() < gzip.uncompressed_len() / 100);
    assert!(parse(profile, gzip.bytes()).is_err());
    let mut buffer = vec![0; MAX_LINE_BYTES];
    assert!(pacn::gzip::read_gzip(gzip.bytes(), &mut buffer).is_err());
    let snappy_batch = valid(Batch::loki(&[LogStream {
        labels: &[("job", "a")],
        entries: &[Entry {
            timestamp_ns: 1,
            line: &line,
            metadata: &[],
        }],
    }]));
    assert!(snappy_batch.wire_len() < snappy_batch.uncompressed_len() / 10);
    assert!(parse(Format::LokiProtobuf, snappy_batch.bytes()).is_err());
    assert!(pacn::snappy::decompress_block(snappy_batch.bytes(), &mut buffer).is_err());
    let encoded = snappy(&snappy_batch);
    assert_eq!(valid(parse(Format::LokiProtobuf, &encoded)).items(), 1);
    let mut too_many = Vec::new();
    for _ in 0..16 {
        too_many.extend_from_slice(&encoded);
    }
    assert_eq!(
        invalid(parse(Format::LokiProtobuf, &too_many)),
        Error::Limit
    );
    // Extremely large declared protobuf length and repeated unknown fields
    // are not allocation requests. An RPC length prefix is not an envelope.
    for data in [
        &[10, 255, 255, 255, 255, 15][..],
        &[10, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 1],
        &[11, 12],
        &[0, 0, 0, 0, 1, 1],
        &[0x80],
        &[0x0f, 1],
    ] {
        assert!(parse(Format::RemoteWrite, data).is_err());
    }
}

#[test]
fn wrong_signal_invalid_utf8_and_bad_thrift_lengths() {
    for signal in [Signal::Metrics, Signal::Logs, Signal::Traces] {
        let f = Format::Otlp(signal, Encoding::Protobuf, Compression::Identity);
        for (expected, doc) in [
            (Signal::Metrics, METRIC_BIN),
            (Signal::Logs, LOG_BIN),
            (Signal::Traces, TRACE_BIN),
        ] {
            if signal != expected {
                assert!(parse(f, doc).is_err());
            }
        }
        let j = Format::Otlp(signal, Encoding::Json, Compression::Identity);
        for (expected, doc) in [
            (Signal::Metrics, METRICS),
            (Signal::Logs, LOGS),
            (Signal::Traces, TRACES),
        ] {
            if signal != expected {
                assert!(parse(j, doc).is_err());
            }
        }
    }
    let mut invalid_text = LOG_BIN.to_vec();
    *valid(invalid_text.last_mut().ok_or(())) = 0xff;
    assert!(
        parse(
            Format::Otlp(Signal::Logs, Encoding::Protobuf, Compression::Identity),
            &invalid_text
        )
        .is_err()
    );
    for (offset, bytes) in [
        (6, &[0x7f, 0xff, 0xff, 0xff][..]),
        (6, &[0xff, 0xff, 0xff, 0xff]),
        (17, &[11]),
        (18, &[0xff, 0xff, 0xff, 0xff]),
        (18, &[0x7f, 0xff, 0xff, 0xff]),
        (18, &[0, 0, 0, 0]),
        (22, &[8]),
        (23, &[0, 0]),
        (23, &[0, 2]),
    ] {
        let mut batch = THRIFT_BIN.to_vec();
        let start: usize = offset;
        valid(
            batch
                .get_mut(start..start.saturating_add(bytes.len()))
                .ok_or(()),
        )
        .copy_from_slice(bytes);
        assert!(
            parse(Format::Jaeger, &batch).is_err(),
            "accepted malformed field at {offset}"
        );
    }
}

#[test]
fn signal_specific_json_checks() {
    let metrics = Format::Otlp(Signal::Metrics, Encoding::Json, Compression::Identity);
    let input = |shape: &str| {
        format!(
            r#"{{"resourceMetrics":[{{"scopeMetrics":[{{"metrics":[{{"name":"x",{shape}}}]}}]}}]}}"#
        )
    };
    for shape in [
        r#""histogram":{"dataPoints":[{"timeUnixNano":"5","count":"2","bucketCounts":["1","1"],"explicitBounds":[10]}]}"#,
        r#""exponentialHistogram":{"dataPoints":[{"timeUnixNano":"5","count":"2","scale":-1,"positive":{"bucketCounts":["2"]}}]}"#,
        r#""sum":{"aggregationTemporality":2,"isMonotonic":true,"dataPoints":[{"timeUnixNano":"5","asDouble":1.2}]}"#,
        r#""summary":{"dataPoints":[{"timeUnixNano":"5","count":"2","sum":1.2,"quantileValues":[{"quantile":0.5,"value":0.6}]}]}"#,
    ] {
        assert_eq!(valid(parse(metrics, input(shape).as_bytes())).items(), 1);
    }
    for shape in [
        r#""histogram":{"dataPoints":[{"timeUnixNano":"5","bucketCounts":[1],"explicitBounds":[10]}]}"#,
        r#""gauge":{"dataPoints":[{"timeUnixNano":"0","asInt":"1"}]}"#,
        r#""gauge":{"dataPoints":[{"timeUnixNano":"1","asInt":"1","asDouble":1.0}]}"#,
        r#""sum":{"aggregationTemporality":"DELTA","dataPoints":[{"timeUnixNano":"1","asInt":"1"}]}"#,
        r#""gauge":{"dataPoints":[{"timeUnixNano":"1","asInt":"1"}]},"sum":{"dataPoints":[]}"#,
    ] {
        assert!(parse(metrics, input(shape).as_bytes()).is_err());
    }
    let logs = Format::Otlp(Signal::Logs, Encoding::Json, Compression::Identity);
    let mut payload = r#"{"bytesValue":"YWJj"}"#.to_string();
    let data = |value: &str| {
        format!(r#"{{"resourceLogs":[{{"scopeLogs":[{{"logRecords":[{{"body":{value}}}]}}]}}]}}"#)
    };
    assert_eq!(valid(parse(logs, data(&payload).as_bytes())).items(), 1);
    for _ in 0..32 {
        payload = format!(r#"{{"arrayValue":{{"values":[{payload}]}}}}"#);
    }
    assert!(parse(logs, data(&payload).as_bytes()).is_err());
}

#[test]
fn packed_histogram_count_and_boundary_validation() {
    use crate::ingestion::proto;
    fn message(key: u8, value: &[u8]) -> Vec<u8> {
        let mut bytes = vec![key, valid(u8::try_from(value.len()))];
        bytes.extend_from_slice(value);
        bytes
    }
    fn histogram(total: u64, counts: &[u64], bounds: &[f64]) -> Vec<u8> {
        let mut point = vec![25, 1, 0, 0, 0, 0, 0, 0, 0, 33];
        point.extend_from_slice(&total.to_le_bytes());
        let buckets: Vec<u8> = counts.iter().flat_map(|x| x.to_le_bytes()).collect();
        point.extend_from_slice(&message(50, &buckets));
        let boundaries: Vec<u8> = bounds.iter().flat_map(|x| x.to_le_bytes()).collect();
        point.extend_from_slice(&message(58, &boundaries));
        let mut metric = message(10, b"foo");
        metric.extend_from_slice(&message(74, &message(10, &point)));
        message(10, &message(18, &message(18, &metric)))
    }
    let f = Format::Otlp(Signal::Metrics, Encoding::Protobuf, Compression::Identity);
    assert_eq!(valid(proto::validate(f, &histogram(3, &[1, 2], &[0.5]))), 1);
    for doc in [
        histogram(4, &[1, 2], &[0.5]),
        histogram(4, &[1, 2, 1], &[0.5, 0.5]),
        histogram(4, &[1, 2, 1], &[0.5]),
        histogram(3, &[1, 2], &[f64::NAN]),
        histogram(0, &[u64::MAX, 1], &[0.5]),
    ] {
        assert!(proto::validate(f, &doc).is_err());
    }
}
