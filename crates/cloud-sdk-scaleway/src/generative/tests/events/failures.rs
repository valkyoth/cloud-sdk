use super::*;

fn fails(request: Request<'_>, fixture: Fixture<'_>, expected: Error, n: usize) {
    exercise_stream(request, fixture, |mode, mut events, trace| {
        for _ in 0..n {
            assert!(ok(next(mode, &mut events)).is_some());
        }
        let Err(error) = next(mode, &mut events) else {
            unreachable!("unexpected event or EOF")
        };
        assert_eq!(error, expected);
        assert_eq!(events.progress().status, StreamStatus::Interrupted);
        assert_eq!(events.progress().events, n);
        assert!(!events.progress().full_output());
        assert_eq!(trace.drops(), 1);
        assert!(matches!(next(mode, &mut events), Err(Error::Closed)));
        assert!(!alloc::format!("{error} {events:?}").contains("private-"));
    });
}

#[test]
fn eof_is_not_completion_and_late_errors_are_not_success() {
    let audio = batch::audio();
    let req = Request::AudioStream(&audio);
    for (tail, expected) in [
        ("", Error::Incomplete),
        ("data: [DONE]\n", Error::Incomplete),
        ("data: [DONE]\n\ndata: [DONE]\n\n", Error::Schema),
        ("data: [DONE]\n\ndata: {}\n\n", Error::Schema),
        (
            "data: [DONE]\n\nevent: error\ndata: private-error\n\n",
            Error::StreamError,
        ),
        ("event: error\ndata: private-error\n\n", Error::StreamError),
        (
            "data: {\"error\":{\"message\":\"private-error\"}}\n\n",
            Error::StreamError,
        ),
        (
            "data: {\"type\":\"response.failed\"}\n\n",
            Error::StreamError,
        ),
        (
            "data: {\"type\":\"delta\",\"delta\":true}\n\n",
            Error::Schema,
        ),
        (
            "data: {\"type\":\"delta\",\"usage\":{\"type\":\"duration\",\"seconds\":-1}}\n\n",
            Error::Schema,
        ),
        ("data: {not-json}\n\n", Error::Schema),
    ] {
        let bytes = alloc::format!("{AUDIO_ONE}{tail}");
        fails(req, Fixture::new(AUDIO, bytes.as_bytes()), expected, 1);
    }
    fails(
        req,
        Fixture::new(AUDIO, DONE.as_bytes()),
        Error::Incomplete,
        0,
    );
    fails(
        req,
        Fixture::new(AUDIO, b"data: \xff\n\n"),
        Error::Schema,
        0,
    );
}

#[test]
fn response_progress_survives_chunks_without_a_response_status() {
    let started = "event: response.in_progress\ndata: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"status\":\"in_progress\",\"output\":[]}\n\n";
    let message = "data: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"output\":[{\"type\":\"message\",\"status\":\"completed\",\"content\":[{\"type\":\"output_text\",\"text\":\"private-text\"}]}]}\n\n";
    let completed = "event: response.completed\ndata: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"status\":\"completed\",\"output\":[]}\n\n";
    let request = responses();
    let stream = Request::ResponseStream(&request);
    let unfinished = alloc::format!("{started}{message}{DONE}");
    fails(
        stream,
        Fixture::new(RESPONSES, unfinished.as_bytes()),
        Error::Incomplete,
        2,
    );
    for (bytes, count) in [
        (alloc::format!("{message}{DONE}"), 1),
        (alloc::format!("{started}{message}{completed}{DONE}"), 3),
    ] {
        exercise_stream(
            stream,
            Fixture::new(RESPONSES, bytes.as_bytes()),
            |mode, mut events, _| {
                for _ in 0..count {
                    assert!(matches!(data(mode, &mut events), EventData::Response(_)));
                }
                end(mode, &mut events, count, bytes.len());
                assert!(events.progress().full_output());
            },
        );
    }
}

#[test]
fn response_completion_requires_each_open_id_to_finish() {
    use serde_json::json;
    let start = json!({"type":"reasoning","id":"a","status":"in_progress"});
    let other = json!({"type":"reasoning","id":"b","status":"in_progress"});
    let finish = json!({"type":"reasoning","id":"a","status":"completed"});
    let finish_other = json!({"type":"reasoning","id":"b","status":"completed"});
    let anonymous = json!({"type":"message","status":"in_progress",
        "content":[{"type":"output_text","text":"private-text"}]});
    let frame = |output: serde_json::Value, status: Option<&str>| {
        let chunk = json!({"id":"r","model":LANGUAGE.id,"output":output,"status":status});
        alloc::format!("data: {chunk}\n\n")
    };
    let request = responses();
    let stream = Request::ResponseStream(&request);
    for (first, last, status) in [
        (json!([start]), json!([finish_other]), None),
        (json!([start, other]), json!([finish_other]), None),
        (json!([start]), json!([]), Some("completed")),
        (json!([anonymous]), json!([finish]), Some("completed")),
        (
            json!([anonymous]),
            json!([{"type":"message","status":"completed"}]),
            None,
        ),
    ] {
        let bytes = alloc::format!("{}{}{DONE}", frame(first, None), frame(last, status));
        fails(
            stream,
            Fixture::new(RESPONSES, bytes.as_bytes()),
            Error::Incomplete,
            2,
        );
    }

    let bytes = alloc::format!(
        "{}{}{}{DONE}",
        frame(json!([start, other]), None),
        frame(json!([start, finish_other]), None),
        frame(json!([finish]), Some("completed")),
    );
    exercise_stream(
        stream,
        Fixture::new(RESPONSES, bytes.as_bytes()),
        |mode, mut events, _| {
            for _ in 0..3 {
                assert!(matches!(data(mode, &mut events), EventData::Response(_)));
            }
            end(mode, &mut events, 3, bytes.len());
            assert!(events.progress().full_output());
        },
    );
}

#[test]
fn response_open_item_storage_is_bounded() {
    let mut protocol = ok(reply::Protocol::new(Request::ResponseStream(&responses())));
    let mut progress = reply::StreamProgress::new();
    for id in 0..=128 {
        let data = alloc::format!(
            r#"{{"id":"r","model":"gpt-oss-120b","output":[{{"type":"reasoning","id":"{id}","status":"in_progress"}}]}}"#
        );
        let frame = sse::Event {
            event: "message",
            data: &data,
            last_event_id: "",
        };
        let result = protocol.decode(frame, FRAMING.max_event_bytes, &mut progress);
        if id == 128 {
            assert!(matches!(result, Err(Error::Limit)));
        } else {
            assert!(ok(result).is_some());
        }
    }
}

#[test]
fn accounting_alone_cannot_finish_an_output_item() {
    let bytes = concat!(
        "data: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"output\":[{\"type\":\"reasoning\",\"id\":\"i\",\"status\":\"in_progress\"}]}\n\n",
        "data: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"output\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":2,\"total_tokens\":3}}\n\n",
        "data: [DONE]\n\n"
    );
    fails(
        Request::ResponseStream(&responses()),
        Fixture::new(RESPONSES, bytes.as_bytes()),
        Error::Incomplete,
        2,
    );
}

#[test]
fn usage_required_exactly_once_and_progress_is_preserved_on_interruption() {
    let input = with_usage();
    let req = Request::ChatStream(&input);
    let valid = "data: {\"id\":\"a\",\"model\":\"gpt-oss-120b\",\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1,\"total_tokens\":4}}\n\n";
    for (record, error) in [
        (alloc::string::String::new(), Error::Incomplete),
        (valid.replace("\"a\"", "\"other\""), Error::Schema),
        (
            valid.replace("gpt-oss-120b", "another-model"),
            Error::Schema,
        ),
        (valid.replace("4}", "5}"), Error::Schema),
        (
            valid.replace("1,\"total_tokens\":4", "257,\"total_tokens\":260"),
            Error::Limit,
        ),
        (alloc::string::String::from(CHAT_ONE), Error::Schema),
    ] {
        let bytes = alloc::format!("{CHAT_ONE}{record}{DONE}");
        fails(req, Fixture::new(CHAT, bytes.as_bytes()), error, 1);
    }
    let bytes = alloc::format!("{CHAT_ONE}{valid}{valid}{DONE}");
    fails(req, Fixture::new(CHAT, bytes.as_bytes()), Error::Schema, 2);
    let bytes = alloc::format!("{CHAT_ONE}{valid}");
    exercise_stream(
        req,
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, _| {
            for _ in 0..2 {
                assert!(ok(next(mode, &mut events)).is_some());
            }
            assert!(matches!(next(mode, &mut events), Err(Error::Incomplete)));
            assert_eq!(
                events.progress().usage,
                Some(StreamUsage::Tokens {
                    input: 3,
                    output: 1,
                    total: 4
                })
            );
        },
    );
}

#[test]
fn fail_closed_on_all_independent_framing_budgets() {
    let audio = batch::audio();
    let bytes = alloc::format!("{AUDIO_ONE}{AUDIO_ONE}{DONE}");
    for (line, event, count, stream, accepted) in [
        (4, 256, 32, 4096, 0),
        (60, 60, 32, 4096, 0),
        (256, 256, 2, 4096, 2),
        (63, 63, 32, AUDIO_ONE.len(), 1),
    ] {
        let mut fixture = Fixture::new(AUDIO, bytes.as_bytes());
        fixture.framing = sse::Limits {
            max_line_bytes: line,
            max_event_bytes: event,
            max_events: count,
            max_stream_bytes: stream,
        };
        fails(
            Request::AudioStream(&audio),
            fixture,
            Error::Limit,
            accepted,
        );
    }
    let mut frame = Fixture::new(AUDIO, b": comment\n: comment\n: comment\n\n");
    frame.framing.max_line_bytes = 16;
    frame.framing.max_event_bytes = 24;
    fails(Request::AudioStream(&audio), frame, Error::Limit, 0);
    for (decoder, chunk) in [(2559, 32), (2560, 0)] {
        let mut scratch = alloc::vec![0xa5;decoder];
        let mut bytes = alloc::vec![0xa5;chunk];
        assert!(
            StreamBuffers::new(
                Buffers::new(&mut [], &mut []),
                FRAMING,
                &mut scratch,
                &mut bytes
            )
            .is_err()
        );
        assert!(scratch.iter().chain(&bytes).all(|b| *b == 0));
    }
}

#[test]
fn progress_counts_bytes_read_even_when_the_last_chunk_crosses_the_limit() {
    let bytes = alloc::format!("{CHAT_ONE}{DONE}");
    let mut fixture = Fixture::new(CHAT, bytes.as_bytes());
    fixture.chunk = CHAT_ONE.len();
    fixture.framing.max_line_bytes = CHAT_ONE.len();
    fixture.framing.max_event_bytes = CHAT_ONE.len();
    fixture.framing.max_stream_bytes = CHAT_ONE.len();
    exercise_stream(
        Request::ChatStream(&chat()),
        fixture,
        |mode, mut events, trace| {
            assert!(matches!(data(mode, &mut events), EventData::Chat(_)));
            assert!(matches!(next(mode, &mut events), Err(Error::Limit)));
            assert_eq!(trace.reads(), 2);
            assert_eq!(events.progress().bytes, bytes.len());
            assert_eq!(events.progress().events, 1);
            assert_eq!(events.progress().status, StreamStatus::Interrupted);
            assert!(!events.progress().full_output());
        },
    );
}

#[test]
fn stalled_or_invalid_reads_are_terminal_even_after_done() {
    let bytes = alloc::format!("{CHAT_ONE}{DONE}");
    for (end, expected) in [
        (End::Fail, Error::Transport),
        (End::Wait, Error::Limit),
        (End::Overflow, Error::Transport),
        (End::Empty, Error::Transport),
    ] {
        let mut fixture = Fixture::new(CHAT, bytes.as_bytes());
        fixture.end = end;
        fails(Request::ChatStream(&chat()), fixture, expected, 1);
    }
}

#[test]
fn explicit_and_polled_cancellation_drop_the_live_source_once() {
    let mut fixture = Fixture::new(AUDIO, AUDIO_ONE.as_bytes());
    fixture.end = End::Pending;
    exercise_stream(
        Request::AudioStream(&batch::audio()),
        fixture,
        |mode, mut events, trace| {
            assert!(ok(next(mode, &mut events)).is_some());
            if mode == 0 {
                assert_eq!(events.cancel().status, StreamStatus::Interrupted);
            } else {
                {
                    let mut ctx = Context::from_waker(Waker::noop());
                    if mode == 1 {
                        let mut read = core::pin::pin!(events.next_async());
                        assert!(read.as_mut().poll(&mut ctx).is_pending());
                    } else {
                        let mut read = core::pin::pin!(events.next_local());
                        assert!(read.as_mut().poll(&mut ctx).is_pending());
                    }
                }
                assert_eq!(events.progress().status, StreamStatus::Interrupted);
                assert!(matches!(next(mode, &mut events), Err(Error::Closed)));
            }
            assert_eq!(trace.drops(), 1);
        },
    );
}

#[test]
fn ready_readers_yield_and_cannot_resume_after_a_dropped_turn() {
    let bytes = alloc::format!("{CHAT_ONE}{DONE}");
    exercise_stream(
        Request::ChatStream(&chat()),
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, trace| {
            if mode == 0 {
                assert!(ok(next(mode, &mut events)).is_some());
                end(mode, &mut events, 1, bytes.len());
            } else {
                let mut ctx = Context::from_waker(Waker::noop());
                if mode == 1 {
                    let mut read = core::pin::pin!(events.next_async());
                    assert!(read.as_mut().poll(&mut ctx).is_pending());
                } else {
                    let mut read = core::pin::pin!(events.next_local());
                    assert!(read.as_mut().poll(&mut ctx).is_pending());
                }
                assert_eq!(trace.reads(), 64);
                assert!(matches!(next(mode, &mut events), Err(Error::Closed)));
            }
            assert_eq!(trace.drops(), 1);
        },
    );
}
