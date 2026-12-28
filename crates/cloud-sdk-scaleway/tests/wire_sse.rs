//! Public SSE pull-decoder integration tests.
#![cfg(feature = "sse")]

use cloud_sdk_scaleway::wire::{
    CodecError,
    sse::{Decoder, Event, Limits},
};

const LIMITS: Limits = Limits {
    max_line_bytes: 64,
    max_event_bytes: 256,
    max_events: 8,
    max_stream_bytes: 1024,
};

const STREAM: &str = concat!(
    "\u{feff}: heartbeat\r\nid: sequence\r\nretry: 25\r\n\r\n",
    "event: replaced\revent: delta\rdata:  before \rdata:\u{2603}:after\r\r",
    "id: x\0y\nunknown: ignored\nretry: 123x\ndata\n\n",
    "id\nevent: unused\n\nevent:\ndata: [DONE]\n\n",
    ": keep-alive\n",
);

fn check_chunks<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> Result<(), CodecError> {
    let mut buffer = vec![0xAA; LIMITS.scratch_bytes()?];
    let expected = [
        Event {
            event: "delta",
            data: " before \n\u{2603}:after",
            last_event_id: "sequence",
        },
        Event {
            event: "message",
            data: "",
            last_event_id: "sequence",
        },
        Event {
            event: "message",
            data: "[DONE]",
            last_event_id: "",
        },
    ];
    let mut expected = expected.iter();
    {
        let mut decoder = Decoder::new(&mut buffer, LIMITS)?;
        for mut chunk in chunks {
            while let Some(event) = decoder.next_event(&mut chunk)? {
                assert_eq!(Some(&event), expected.next());
                assert!(!format!("{event:?}").contains("sequence"));
            }
            assert!(chunk.is_empty());
        }
        assert!(expected.next().is_none());
        assert_eq!(decoder.retry_millis(), Some(25));
        assert!(!format!("{decoder:?}").contains("sequence"));
        decoder.finish()?;
        assert_eq!(decoder.finish(), Err(CodecError::Closed));
    }
    assert!(buffer.iter().all(|b| *b == 0));
    Ok(())
}

#[test]
fn sse_every_split_including_crlf_bom_and_utf8() -> Result<(), CodecError> {
    let bytes = STREAM.as_bytes();
    for split in 0..=bytes.len() {
        let (first, last) = bytes.split_at(split);
        check_chunks([first, last])?;
    }
    check_chunks(bytes.chunks(1))
}

#[test]
fn pull_stops_at_one_event_and_leaves_the_tail() -> Result<(), CodecError> {
    let mut storage = [0; 512];
    let mut decoder = Decoder::new(&mut storage, LIMITS)?;
    let mut stream = b"data: first\n\ndata: second\n\n".as_slice();
    assert_eq!(
        decoder.next_event(&mut stream)?.map(|e| e.data),
        Some("first")
    );
    assert_eq!(stream, b"data: second\n\n");
    assert_eq!(
        decoder.next_event(&mut stream)?.map(|e| e.data),
        Some("second")
    );
    assert!(stream.is_empty());
    decoder.finish()
}

fn decode(mut input: &[u8], limits: Limits) -> Result<(), CodecError> {
    let mut buffer = vec![0xAA; limits.scratch_bytes()?];
    let mut decoder = Decoder::new(&mut buffer, limits)?;
    while decoder.next_event(&mut input)?.is_some() {}
    decoder.finish()
}

#[test]
fn sse_limits_are_independent_and_include_ignored_bytes() -> Result<(), CodecError> {
    let body = b":c\r\ndata:x\r\n\r\n";
    let exact = Limits {
        max_line_bytes: 6,
        max_event_bytes: 10,
        max_events: 1,
        max_stream_bytes: body.len(),
    };
    decode(body, exact)?;
    for limits in [
        Limits {
            max_line_bytes: 5,
            ..exact
        },
        Limits {
            max_event_bytes: 9,
            ..exact
        },
        Limits {
            max_events: 0,
            ..exact
        },
        Limits {
            max_stream_bytes: body.len().saturating_sub(1),
            ..exact
        },
    ] {
        assert_eq!(decode(body, limits), Err(CodecError::Limit));
    }
    assert_eq!(decode(b"data\n\ndata\n\n", exact), Err(CodecError::Limit));
    assert_eq!(decode(b":1\n:2\n:3\n:4\n\n", exact), Err(CodecError::Limit));
    assert_eq!(
        decode(
            b"\n\n\n\n\n\n",
            Limits {
                max_stream_bytes: 5,
                ..LIMITS
            }
        ),
        Err(CodecError::Limit)
    );
    assert_eq!(
        decode(b"retry: 18446744073709551616\n\n", LIMITS),
        Err(CodecError::Limit)
    );
    Ok(())
}

#[test]
fn rejected_scratch_does_not_mutate_storage() {
    let mut short = [0xAA; 3];
    assert_eq!(
        Decoder::new(&mut short, LIMITS).err(),
        Some(CodecError::BufferTooSmall)
    );
    for limits in [
        Limits {
            max_line_bytes: usize::MAX,
            ..LIMITS
        },
        Limits {
            max_event_bytes: usize::MAX,
            ..LIMITS
        },
    ] {
        assert_eq!(
            Decoder::new(&mut short, limits).err(),
            Some(CodecError::Limit)
        );
    }
    assert_eq!(short, [0xAA; 3]);
}

#[test]
fn incomplete_lines_and_invalid_utf8_are_terminal() -> Result<(), CodecError> {
    for input in [
        b"data:x".as_slice(),
        b"data:x\n",
        b"event:error\n",
        b"data:x\n\ndata:y\r\n",
    ] {
        assert_eq!(decode(input, LIMITS), Err(CodecError::Truncated));
    }
    for input in [b":\xff\n".as_slice(), b"data: \xe2\x82", b"ignore:\xff\n\n"] {
        assert_eq!(decode(input, LIMITS), Err(CodecError::InvalidUtf8));
    }
    let mut storage = [0xAA; 512];
    {
        let mut decoder = Decoder::new(&mut storage, LIMITS)?;
        let mut stream = b"data:\xff\ndata:x\n\n".as_slice();
        assert_eq!(
            decoder.next_event(&mut stream),
            Err(CodecError::InvalidUtf8)
        );
        assert_eq!(decoder.next_event(&mut stream), Err(CodecError::Closed));
        assert_eq!(decoder.finish(), Err(CodecError::Closed));
    }
    assert_eq!(storage, [0; 512]);
    decode(b"", LIMITS)?;
    decode(b"data:x\r\r", LIMITS)?;
    decode(b"\xef\xbb\xbf", LIMITS)
}
