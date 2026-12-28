use super::*;
use alloc::{format, vec, vec::Vec};

mod bounds;
mod http;

#[track_caller]
fn valid<T, E: core::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("fixture rejected: {e:?}"))
}

#[track_caller]
fn invalid<T, E>(r: Result<T, E>) -> E {
    r.err()
        .unwrap_or_else(|| unreachable!("invalid fixture accepted"))
}

const LOKI: &[u8] = br#"{"streams":[{"stream":{"job":"fixture"},"values":[["1234567890","private text",{"id":"a"}]]}]}"#;
const LOGS: &[u8] = br#"{"resourceLogs":[{"scopeLogs":[{"logRecords":[{"body":{"stringValue":"private text"}},{"body":{"intValue":"5"}}]}]}]}"#;
const METRICS: &[u8] = br#"{"resourceMetrics":[{"scopeMetrics":[{"metrics":[{"name":"foo","gauge":{"dataPoints":[{"timeUnixNano":"5","asInt":"1"}]}}]}]}]}"#;
const TRACES: &[u8] = br#"{"resourceSpans":[{"scopeSpans":[{"spans":[{"name":"foo","traceId":"1234567890abcdef1234567890abcdef","spanId":"1234567890abcdef","startTimeUnixNano":"1","endTimeUnixNano":"5"}]}]}]}"#;
const ZIPKIN: &[u8] = br#"[{"traceId":"1234567890abcdef","id":"0123456789abcdef","localEndpoint":{"serviceName":"svc","ipv4":"127.0.0.1"},"name":"foo","duration":5}]"#;

fn parse(format: Format, data: &[u8]) -> Result<Batch, Error> {
    let mut input = data.to_vec();
    let result = Batch::from_uncompressed(format, &mut input);
    assert!(input.iter().all(|b| *b == 0));
    result
}

#[test]
fn gzip_roundtrip_and_decoded_bound() {
    let batch = valid(parse(Format::LokiJson(Compression::Gzip), LOKI));
    let mut decoded = vec![0; LOKI.len()];
    let n = valid(pacn::gzip::read_gzip(batch.bytes(), &mut decoded));
    assert_eq!(n, LOKI.len());
    assert_eq!(decoded, LOKI);
    assert!(pacn::gzip::read_gzip(batch.bytes(), &mut [0; 16]).is_err());
    assert_eq!(format!("{batch:?}"), "Batch([redacted])");
}

// Independent v1 WriteRequest, PushRequest, Export requests, ListOfSpans
// and binary Batch fixtures. No production encoder constructs these vectors.
const METRIC_BIN: &[u8] = &[
    10, 31, 18, 29, 18, 27, 10, 3, 102, 111, 111, 42, 20, 10, 18, 25, 5, 0, 0, 0, 0, 0, 0, 0, 49,
    1, 0, 0, 0, 0, 0, 0, 0,
];
const LOG_BIN: &[u8] = &[
    10, 20, 18, 18, 18, 16, 42, 14, 10, 12, 112, 114, 105, 118, 97, 116, 101, 32, 116, 101, 120,
    116,
];
const TRACE_BIN: &[u8] = &[
    10, 55, 18, 53, 18, 51, 10, 16, 49, 50, 51, 52, 53, 54, 55, 56, 57, 48, 97, 98, 99, 100, 101,
    102, 18, 8, 49, 50, 51, 52, 53, 54, 55, 56, 42, 3, 102, 111, 111, 57, 1, 0, 0, 0, 0, 0, 0, 0,
    65, 5, 0, 0, 0, 0, 0, 0, 0,
];
const ZIP_BIN: &[u8] = &[
    10, 20, 10, 8, 49, 50, 51, 52, 53, 54, 55, 56, 26, 8, 97, 98, 99, 100, 101, 102, 103, 104,
];
const PROM_BIN: &[u8] = &[
    10, 30, 10, 15, 10, 8, 95, 95, 110, 97, 109, 101, 95, 95, 18, 3, 102, 111, 111, 18, 11, 9, 0,
    0, 0, 0, 0, 0, 240, 63, 16, 42,
];
const LOKI_BIN: &[u8] = &[
    10, 27, 10, 11, 123, 106, 111, 98, 61, 34, 115, 118, 99, 34, 125, 18, 12, 10, 4, 8, 1, 16, 5,
    18, 4, 116, 101, 120, 116,
];
const THRIFT_BIN: &[u8] = &[
    12, 0, 1, 11, 0, 1, 0, 0, 0, 3, 115, 118, 99, 0, 15, 0, 2, 12, 0, 0, 0, 1, 10, 0, 1, 0, 0, 0,
    0, 0, 0, 0, 1, 10, 0, 2, 0, 0, 0, 0, 0, 0, 0, 2, 10, 0, 3, 0, 0, 0, 0, 0, 0, 0, 3, 10, 0, 4, 0,
    0, 0, 0, 0, 0, 0, 4, 11, 0, 5, 0, 0, 0, 2, 111, 112, 8, 0, 7, 0, 0, 0, 1, 10, 0, 8, 0, 0, 0, 0,
    0, 0, 0, 44, 10, 0, 9, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0,
];

const BINARY: &[(Format, &[u8])] = &[
    (Format::RemoteWrite, PROM_BIN),
    (Format::LokiProtobuf, LOKI_BIN),
    (
        Format::Otlp(Signal::Metrics, Encoding::Protobuf, Compression::Identity),
        METRIC_BIN,
    ),
    (
        Format::Otlp(Signal::Logs, Encoding::Protobuf, Compression::Identity),
        LOG_BIN,
    ),
    (
        Format::Otlp(Signal::Traces, Encoding::Protobuf, Compression::Identity),
        TRACE_BIN,
    ),
    (
        Format::Zipkin(Encoding::Protobuf, Compression::Identity),
        ZIP_BIN,
    ),
    (Format::Jaeger, THRIFT_BIN),
];

const JSON: &[(Format, &[u8])] = &[
    (Format::LokiJson(Compression::Identity), LOKI),
    (
        Format::Otlp(Signal::Metrics, Encoding::Json, Compression::Identity),
        METRICS,
    ),
    (
        Format::Otlp(Signal::Logs, Encoding::Json, Compression::Identity),
        LOGS,
    ),
    (
        Format::Otlp(Signal::Traces, Encoding::Json, Compression::Identity),
        TRACES,
    ),
    (
        Format::Zipkin(Encoding::Json, Compression::Identity),
        ZIPKIN,
    ),
];

#[test]
fn all_documents_and_every_nonempty_truncation() {
    for &(format, data) in BINARY.iter().chain(JSON) {
        let batch = valid(parse(format, data));
        assert_eq!(batch.uncompressed_len(), data.len());
        assert_eq!(batch.items(), if data == LOGS { 2 } else { 1 });
        assert_eq!(batch.format(), format);
        for n in 0..data.len() {
            assert!(
                parse(format, valid(data.get(..n).ok_or(()))).is_err(),
                "{format:?} accepted prefix {n}"
            );
        }
        let mut trailing = data.to_vec();
        trailing.push(0);
        assert!(parse(format, &trailing).is_err());
    }
}

fn snappy(batch: &Batch) -> Vec<u8> {
    let mut buffer = vec![0; batch.uncompressed_len()];
    assert_eq!(
        valid(pacn::snappy::decompress_block(batch.bytes(), &mut buffer)),
        buffer.len()
    );
    buffer
}

#[test]
fn typed_encoders_match_literal_wire_documents() {
    let prom = valid(Batch::remote_write(&[Series {
        labels: &[("__name__", "foo")],
        samples: &[Sample {
            timestamp_ms: 42,
            value: 1.0,
        }],
    }]));
    assert_eq!(snappy(&prom), PROM_BIN);
    let loki = valid(Batch::loki(&[LogStream {
        labels: &[("job", "svc")],
        entries: &[Entry {
            timestamp_ns: 1_000_000_005,
            line: "text",
            metadata: &[],
        }],
    }]));
    assert_eq!(snappy(&loki), LOKI_BIN);
    let structured = valid(Batch::loki(&[LogStream {
        labels: &[("job", "a\n\"\\b"), ("role", "test")],
        entries: &[Entry {
            timestamp_ns: 5,
            line: "test",
            metadata: &[("abc", "data")],
        }],
    }]));
    assert_eq!(
        valid(parse(Format::LokiProtobuf, &snappy(&structured))).items(),
        1
    );
}

#[test]
fn limits_and_duplicate_or_ambiguous_shape() {
    let sample = Sample {
        timestamp_ms: 10,
        value: 1.0,
    };
    let series = |samples: &[Sample]| {
        Batch::remote_write(&[Series {
            labels: &[("__name__", "a")],
            samples,
        }])
    };
    assert_eq!(invalid(series(&[sample, sample])), Error::Time);
    assert_eq!(
        invalid(series(&vec![sample; MAX_ITEMS.saturating_add(1)])),
        Error::Limit
    );
    assert_eq!(invalid(series(&[])), Error::Empty);
    for labels in [
        &[("a", "b"), ("a", "c")],
        &[("z", "b"), ("__name__", "n")],
        &[("__name__", "1abc"), ("a", "c")],
    ] {
        assert_eq!(
            invalid(Batch::remote_write(&[Series {
                labels,
                samples: &[sample]
            }])),
            Error::Label
        );
    }
    let long_line = "a".repeat(MAX_LINE_BYTES.saturating_add(1));
    assert_eq!(
        invalid(Batch::loki(&[LogStream {
            labels: &[("job", "ok")],
            entries: &[Entry {
                timestamp_ns: 1,
                line: &long_line,
                metadata: &[]
            }]
        }])),
        Error::Limit
    );
    let f = Format::LokiJson(Compression::Identity);
    assert_eq!(
        invalid(parse(f, &vec![0; MAX_BATCH_BYTES.saturating_add(1)])),
        Error::Limit
    );
    for input in [
        br#"{"streams":[],"streams":[]}"#.as_slice(),
        br#"{"streams":[{"stream":{"job":"log"},"values":[[50,"line"]]}]}"#,
        br#"{"streams":[{"stream":{"job":"x"},"values":[["1","x",{"id":{}}]]}]}"#,
        br#"{"streams":[{"stream":{},"values":[["1","a"]]}]}"#,
    ] {
        assert!(parse(f, input).is_err());
    }
}
