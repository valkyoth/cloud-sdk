use super::*;

#[test]
fn tool_fragments_remain_inert_across_multiple_choices() {
    let mut request = chat();
    request.options.n = Field::Value(2);
    let bytes = concat!(
        "data: {\"id\":\"a\",\"model\":\"gpt-oss-120b\",\"choices\":[{\"index\":1,\"message\":{\"role\":\"assistant\",\"content\":\"private-response\"},\"finish_reason\":\"stop\"},",
        "{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"private-call\",\"type\":\"function\",\"function\":{\"name\":\"private-tool\",\"arguments\":\"{\"}}]}}]}\n\n",
        "data: {\"id\":\"a\",\"model\":\"gpt-oss-120b\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    exercise_stream(
        Request::ChatStream(&request),
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, _| {
            for part in ["{", "}"] {
                let EventData::Chat(chat) = data(mode, &mut events) else {
                    unreachable!()
                };
                let args = chat
                    .choices
                    .last()
                    .and_then(|c| c.delta.as_ref())
                    .and_then(|d| d.tool_calls.as_ref())
                    .and_then(|t| t.first())
                    .and_then(|t| t.function.as_ref())
                    .and_then(|f| f.arguments.as_ref());
                assert!(args.is_some_and(|s| s.inspect(|s| s == part)));
            }
            end(mode, &mut events, 2, bytes.len());
            assert!(events.progress().full_output());
        },
    );
}

#[test]
fn length_limited_is_clean_but_not_full_output() {
    let bytes = alloc::format!("{CHAT_ONE}{DONE}").replace("\"stop\"", "\"length\"");
    exercise_stream(
        Request::ChatStream(&chat()),
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, _| {
            assert!(ok(next(mode, &mut events)).is_some());
            end(mode, &mut events, 1, bytes.len());
            assert!(events.progress().length_limited);
            assert!(!events.progress().full_output());
        },
    );
}

#[test]
fn missing_or_inconsistent_choice_evidence_cannot_complete() {
    for bytes in [
        CHAT_ONE.replace("\"stop\"", "\"tool_calls\""),
        CHAT_ONE.replace("\"index\":0", "\"index\":1"),
        CHAT_ONE.replace("\"content\":\"private-text\"", "\"role\":\"assistant\""),
        CHAT_ONE.replace(
            "\"content\":\"private-text\"",
            "\"tool_calls\":[{\"index\":128}]",
        ),
        CHAT_ONE.replace(
            "\"content\":\"private-text\"",
            "\"tool_calls\":[{\"index\":0},{\"index\":0}]",
        ),
        CHAT_ONE.replace("\"model\":\"gpt-oss-120b\"", "\"model\":\"other\""),
    ] {
        exercise_stream(
            Request::ChatStream(&chat()),
            Fixture::new(CHAT, bytes.as_bytes()),
            |mode, mut events, _| {
                assert!(matches!(next(mode, &mut events), Err(Error::Schema)));
            },
        );
    }
    let bytes = alloc::format!("{CHAT_ONE}{DONE}").replace("\"stop\"", "null");
    exercise_stream(
        Request::ChatStream(&chat()),
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, _| {
            assert!(ok(next(mode, &mut events)).is_some());
            assert!(matches!(next(mode, &mut events), Err(Error::Incomplete)));
        },
    );
}

#[test]
fn unfinished_response_and_unknown_audio_types_never_imply_success() {
    let partial = "data: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"status\":\"in_progress\",\"output\":[{\"type\":\"reasoning\",\"id\":\"private-id\"}]}\n\ndata: [DONE]\n\n";
    exercise_stream(
        Request::ResponseStream(&responses()),
        Fixture::new(RESPONSES, partial.as_bytes()),
        |mode, mut events, _| {
            assert!(ok(next(mode, &mut events)).is_some());
            assert!(matches!(next(mode, &mut events), Err(Error::Incomplete)));
        },
    );
    let incomplete = partial.replace("\"in_progress\"", "\"completed\"").replace(
        "\"type\":\"reasoning\"",
        "\"type\":\"reasoning\",\"status\":\"incomplete\"",
    );
    exercise_stream(
        Request::ResponseStream(&responses()),
        Fixture::new(RESPONSES, incomplete.as_bytes()),
        |mode, mut events, _| {
            assert!(matches!(next(mode, &mut events), Err(Error::Incomplete)));
        },
    );
    let unknown = AUDIO_ONE.replace("transcript.text.delta", "unknown");
    exercise_stream(
        Request::AudioStream(&batch::audio()),
        Fixture::new(AUDIO, unknown.as_bytes()),
        |mode, mut events, _| {
            assert!(matches!(next(mode, &mut events), Err(Error::Schema)));
        },
    );
}

#[test]
fn conflicting_stream_flags_never_prepare() {
    let mut chat = chat();
    chat.options.stream = Field::Value(false);
    let mut response = responses();
    response.options.stream = Field::Value(false);
    let mut audio = batch::audio();
    audio.stream = Some(false);
    for req in [
        Request::AudioStream(&audio),
        Request::ChatStream(&chat),
        Request::ResponseStream(&response),
    ] {
        let mut bytes = [0xa5; 8192];
        assert!(matches!(
            req.prepare(
                project(),
                GenerativePath::Project,
                LIMITS,
                &mut Workspace::default(),
                &mut bytes
            ),
            Err(Error::Input)
        ));
        assert!(bytes.iter().all(|b| *b == 0));
    }
}
