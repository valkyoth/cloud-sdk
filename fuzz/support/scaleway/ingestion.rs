//! Uncompressed batches only. HTTP content coding is always SDK-selected.
use crate::binary;
use cloud_sdk_scaleway::ingestion::{
    Batch, Compression, Encoding, Entry, Error, Format, LogStream, MAX_BATCH_BYTES, MAX_ITEMS,
    MAX_LINE_BYTES, Sample, Series, Signal,
};

fn parse(format: Format, data: &[u8]) -> Option<usize> {
    let mut plain = data.to_vec();
    let result = Batch::from_uncompressed(format, &mut plain);
    assert!(plain.iter().all(|v| *v == 0));
    let batch = result.ok()?;
    assert_eq!(batch.format(), format);
    assert_eq!(batch.uncompressed_len(), data.len());
    assert_eq!(format!("{batch:?}"), "Batch([redacted])");
    assert!((1..=MAX_ITEMS).contains(&batch.items()));
    assert!((1..=MAX_BATCH_BYTES).contains(&batch.wire_len()));
    if format.content_encoding().is_none() && format != Format::LokiProtobuf {
        assert_eq!(batch.wire_len(), data.len());
    }
    Some(batch.items())
}

fn metric(text: &str) -> bool {
    let samples = [
        Sample {
            timestamp_ms: 1,
            value: 0.0,
        },
        Sample {
            timestamp_ms: 2,
            value: 2.5,
        },
    ];
    let labels = [("__name__", text)];
    let result = Batch::remote_write(&[Series {
        labels: &labels,
        samples: &samples,
    }]);
    // The Prometheus metric grammar is narrower than a UTF-8 Loki line.
    let valid = (1..=1024).contains(&text.len())
        && !text.starts_with(|c: char| c.is_ascii_digit())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':'));
    if !valid {
        assert_eq!(result.err(), Some(Error::Label));
        return false;
    }
    let batch = result.expect("valid metric");
    assert_eq!(batch.format(), Format::RemoteWrite);
    assert_eq!(batch.items(), 2);
    let repeated = [samples[0], samples[0]];
    assert_eq!(
        Batch::remote_write(&[Series {
            labels: &labels,
            samples: &repeated
        }])
        .err(),
        Some(Error::Time)
    );
    true
}

pub(super) fn log_line(text: &str) -> bool {
    let stream = LogStream {
        labels: &[("job", "api")],
        entries: &[Entry {
            timestamp_ns: 42,
            line: text,
            metadata: &[],
        }],
    };
    let result = Batch::loki(&[stream]);
    if text.len() > MAX_LINE_BYTES {
        assert_eq!(result.err(), Some(Error::Limit));
        return false;
    }
    let batch = result.expect("bounded log line");
    assert_eq!(batch.items(), 1);
    assert_eq!(batch.format(), Format::LokiProtobuf);
    true
}

pub fn exercise(data: &[u8]) -> bool {
    let Some((&tag, source)) = data.split_first() else {
        return false;
    };
    let Some(input) = binary::bytes(source) else {
        return false;
    };
    let encoding = if tag.is_ascii_uppercase() {
        Encoding::Protobuf
    } else {
        Encoding::Json
    };
    let format = |coding| match tag.to_ascii_lowercase() {
        b'm' => Format::Otlp(Signal::Metrics, encoding, coding),
        b'l' => Format::Otlp(Signal::Logs, encoding, coding),
        b't' => Format::Otlp(Signal::Traces, encoding, coding),
        b'z' => Format::Zipkin(encoding, coding),
        _ => Format::LokiJson(coding),
    };
    match tag {
        b'P' => parse(Format::RemoteWrite, &input).is_some(),
        b'K' => parse(Format::LokiProtobuf, &input).is_some(),
        b'J' => parse(Format::Jaeger, &input).is_some(),
        b's' => core::str::from_utf8(&input).is_ok_and(|text| {
            let metric_ok = metric(text);
            let log_ok = log_line(text);
            metric_ok && log_ok
        }),
        b'm' | b'l' | b't' | b'z' | b'k' | b'M' | b'L' | b'T' | b'Z' => {
            let plain = parse(format(Compression::Identity), &input);
            let zipped = parse(format(Compression::Gzip), &input);
            assert_eq!(plain, zipped);
            plain.is_some()
        }
        _ => false,
    }
}

#[test]
fn typed_metric_and_log_have_independent_limits() {
    for (name, valid) in [
        ("", false),
        (":api_2", true),
        ("2api", false),
        ("a b", false),
    ] {
        assert_eq!(metric(name), valid);
        assert!(log_line(name));
    }
    for len in [1024, 1025] {
        let name = "m".repeat(len);
        assert_eq!(metric(&name), len == 1024);
        assert!(log_line(&name));
    }
}
