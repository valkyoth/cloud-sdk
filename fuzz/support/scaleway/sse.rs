//! Chunk boundaries must not change dispatched frames, retry hints or failure.
use cloud_sdk_scaleway::wire::{
    CodecError,
    sse::{Decoder, Limits},
};

pub const LIMITS: Limits = Limits {
    max_line_bytes: 1024,
    max_event_bytes: 4096,
    max_events: 64,
    max_stream_bytes: 16_384,
};

#[derive(Debug, PartialEq, Eq)]
struct Trace {
    events: Vec<(String, String, String)>,
    retry: Option<u64>,
    status: Result<(), CodecError>,
}

fn run(data: &[u8], width: usize) -> Trace {
    let mut scratch = vec![0xa5; LIMITS.scratch_bytes().expect("fixed bounds")];
    let mut events = Vec::new();
    let mut decoder = Decoder::new(&mut scratch, LIMITS).expect("adequate scratch");
    let status = (|| {
        for mut chunk in data.chunks(width) {
            while !chunk.is_empty() {
                let before = chunk.len();
                if let Some(event) = decoder.next_event(&mut chunk)? {
                    assert!(events.len() < LIMITS.max_events);
                    assert!(event.data.len() <= LIMITS.max_event_bytes);
                    assert!(!event.event.is_empty());
                    events.push((
                        event.event.to_owned(),
                        event.data.to_owned(),
                        event.last_event_id.to_owned(),
                    ));
                } else {
                    assert!(chunk.is_empty());
                }
                assert!(chunk.len() < before);
            }
        }
        decoder.finish()
    })();
    let retry = decoder.retry_millis();
    assert_eq!(decoder.finish(), Err(CodecError::Closed));
    drop(decoder);
    assert!(scratch.iter().all(|b| *b == 0));
    Trace {
        events,
        retry,
        status,
    }
}

pub fn exercise(data: &[u8]) -> bool {
    let trace = run(data, data.len().max(1));
    let stride = 1 + usize::from(data.first().copied().unwrap_or_default() % 61);
    assert_eq!(trace, run(data, stride));
    if data.len() <= 2048 {
        assert_eq!(trace, run(data, 1));
    }
    trace.status.is_ok() && !trace.events.is_empty()
}

#[test]
fn joined_fields_and_persistent_id_are_exact() {
    let bytes = include_bytes!("../../seeds/scaleway_sse/frames.seed");
    for width in 1..=bytes.len() {
        let trace = run(bytes, width);
        assert_eq!(trace.status, Ok(()));
        assert_eq!(trace.retry, Some(25));
        assert_eq!(
            trace.events,
            [
                (
                    "update".to_owned(),
                    "first\nsecond".to_owned(),
                    "42".to_owned()
                ),
                ("message".to_owned(), "[DONE]".to_owned(), "42".to_owned()),
            ]
        );
    }
}
