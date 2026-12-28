//! Boundaries above the normal replay budget. Only local preparation or decode.
use super::{cockpit, control, generative, ingestion, remote_read};
use cloud_sdk_scaleway::{
    cockpit::remote_read::{Error as ReadError, Matcher, Prepared, Query},
    endpoint::CockpitKind,
    generative::{Error as GenerateError, Schema},
    ingestion::{Batch, Error, Format, MAX_BATCH_BYTES, MAX_ITEMS, MAX_LINE_BYTES, Sample, Series},
};

use super::{
    binary,
    fixture::{BOUNDS, source},
};

#[test]
fn remote_read_sample_is_complete_or_rejected() {
    let seed = include_str!("../../seeds/scaleway_remote_read/sample.seed");
    let block = binary::bytes(seed.trim_end().as_bytes()).expect("hex");
    for cut in 0..block.len() {
        assert!(
            !remote_read::exercise(&block[..cut]),
            "partial length {cut}"
        );
    }
    let labels = [Matcher::equal("__name__", "up")];
    let queries = [Query {
        start_ms: 1,
        end_ms: 2,
        matchers: &labels,
    }];
    let mut buffer = [0xa5; 96];
    let mut decode = |bytes: &[u8]| {
        let prepared = Prepared::new(source(CockpitKind::Metrics), &queries, BOUNDS, &mut buffer)
            .expect("fixture");
        let reply = prepared.decode_block(bytes);
        assert!(buffer.iter().all(|&b| b == 0));
        reply
    };
    let reply = decode(&block).expect("complete sample");
    let samples = reply.results()[0].series()[0].samples();
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].timestamp_ms(), 1);
    assert_eq!(samples[0].value(), 1.);
    assert_eq!(
        decode(&vec![0; BOUNDS.response_bytes + 1]).err(),
        Some(ReadError::Limit)
    );
    assert_eq!(
        decode(b"\xff\xff\xff\xff\x0f").err(),
        Some(ReadError::Limit)
    );
    assert_eq!(
        decode(b"\x82\x00\x04\x0a\x00").err(),
        Some(ReadError::BlockLength)
    );
}

#[test]
fn remote_read_binds_selection_count_and_origin() {
    let labels = [Matcher::equal("__name__", "up")];
    let queries = (0..17)
        .map(|start_ms| Query {
            start_ms,
            end_ms: start_ms + 1,
            matchers: &labels,
        })
        .collect::<Vec<_>>();
    let mut buffer = [0xa5; 2048];
    let mut check = |kind, queries: &[Query<'_>]| {
        buffer.fill(0xa5);
        let result =
            Prepared::new(source(kind), queries, BOUNDS, &mut buffer).map(|p| p.query_count());
        assert!(buffer.iter().all(|&b| b == 0));
        result
    };
    assert_eq!(check(CockpitKind::Metrics, &queries[..16]), Ok(16));
    assert_eq!(check(CockpitKind::Metrics, &queries), Err(ReadError::Limit));
    assert_eq!(
        check(CockpitKind::Logs, &queries[..1]),
        Err(ReadError::Scope)
    );
    assert_eq!(
        check(CockpitKind::Metrics, &[queries[0]; 2]),
        Err(ReadError::Invalid)
    );
    let unsorted = [Matcher::equal("instance", "vm"), labels[0]];
    let q = Query {
        matchers: &unsorted,
        ..queries[0]
    };
    assert_eq!(check(CockpitKind::Metrics, &[q]), Err(ReadError::Label));
}

#[test]
fn telemetry_source_line_and_item_limits() {
    let mut input = vec![0xa5; MAX_BATCH_BYTES + 1];
    let result = Batch::from_uncompressed(Format::RemoteWrite, &mut input);
    assert_eq!(result.err(), Some(Error::Limit));
    assert!(input.iter().all(|&v| v == 0));
    let mut line = vec![b'x'; MAX_LINE_BYTES + 1];
    line[0] = b's';
    assert!(ingestion::exercise(&line));
    line.push(b'x');
    assert!(!ingestion::exercise(&line));
    let samples = (0..=MAX_ITEMS)
        .map(|n| Sample {
            timestamp_ms: i64::try_from(n).expect("bounded"),
            value: 1.0,
        })
        .collect::<Vec<_>>();
    let encode = |samples: &[Sample]| {
        Batch::remote_write(&[Series {
            labels: &[("__name__", "up")],
            samples,
        }])
    };
    assert_eq!(
        encode(&samples[..MAX_ITEMS]).expect("full batch").items(),
        MAX_ITEMS
    );
    assert_eq!(encode(&samples).err(), Some(Error::Limit));
}

#[test]
fn binary_fixtures_are_checked_as_bytes_not_just_hex() {
    for seed in [
        include_str!("../../seeds/scaleway_ingestion/thrift_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/prom_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/log_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/trace_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/metric_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/loki_bin.seed"),
        include_str!("../../seeds/scaleway_ingestion/zip_bin.seed"),
    ] {
        let (&tag, source) = seed.trim_end().as_bytes().split_first().expect("selector");
        let mut bytes = vec![tag];
        bytes.extend_from_slice(&binary::bytes(source).expect("hex"));
        assert!(ingestion::exercise(&bytes));
        bytes.pop();
        assert!(!ingestion::exercise(&bytes));
    }
}

#[test]
fn exact_buffer_and_overflow_across_control_and_cockpit() {
    for (seed, handler, limit) in [
        (
            include_str!("../../seeds/scaleway_cockpit/metric.seed"),
            cockpit::exercise as fn(&[u8]) -> bool,
            BOUNDS.response_bytes + 1,
        ),
        (
            include_str!("../../seeds/scaleway_control/page.seed"),
            control::exercise,
            16_384,
        ),
    ] {
        let mut input = seed.as_bytes().to_vec();
        input.resize(limit, b' ');
        assert!(handler(&input));
        input.push(b' ');
        assert!(!handler(&input));
    }
    let expr = "a".repeat(8193);
    for tag in ["q", "w"] {
        assert!(!cockpit::exercise(format!("{tag}{expr}").as_bytes()));
    }
}

#[test]
fn generation_schemas_files_and_escaped_output() {
    let mut schema = "{}".to_owned();
    schema.push_str(&" ".repeat(1_048_576 - 2));
    assert!(Schema::new(&schema).is_ok());
    schema.push(' ');
    assert_eq!(Schema::new(&schema).err(), Some(GenerateError::Limit));
    let mut audio = vec![0xff; 4097];
    audio[0] = b'a';
    assert!(generative::exercise(&audio));
    audio.push(1);
    assert!(!generative::exercise(&audio));
    assert!(!generative::exercise(
        format!("c{}", "\"".repeat(4096)).as_bytes()
    ));
    assert!(generative::exercise(
        format!("c{}", "\"".repeat(1000)).as_bytes()
    ));
    assert!(!generative::exercise(
        b"bhttps://fixture.s3.fr-par.scw.cloud/input.jsonl?version=1"
    ));
}
