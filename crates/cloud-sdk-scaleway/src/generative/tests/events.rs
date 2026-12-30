use super::*;
use crate::wire::sse;
mod failures;
mod handshake;
mod shapes;
mod source;
pub(super) use source::Source;
use source::{End, Trace};

const CHAT: &str = "/v1/chat/completions";
const AUDIO: &str = "/v1/audio/transcriptions";
const RESPONSES: &str = "/v1/responses";
const DONE: &str = "data: [DONE]\n\n";
const FRAMING: sse::Limits = sse::Limits {
    max_line_bytes: 512,
    max_event_bytes: 1024,
    max_events: 32,
    max_stream_bytes: 4096,
};
const CHAT_ONE: &str = "data: {\"id\":\"a\",\"model\":\"gpt-oss-120b\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"private-text\"},\"finish_reason\":\"stop\"}]}\n\n";
const AUDIO_ONE: &str = "data: {\"type\":\"transcript.text.delta\",\"delta\":\"private-text\"}\n\n";

#[derive(Clone, Copy)]
struct Fixture<'a> {
    path: &'a str,
    bytes: &'a [u8],
    framing: sse::Limits,
    chunk: usize,
    end: End,
}

impl<'a> Fixture<'a> {
    fn new(path: &'a str, bytes: &'a [u8]) -> Self {
        Self {
            path,
            bytes,
            framing: FRAMING,
            chunk: 1,
            end: End::Clean,
        }
    }
    fn exchange(self, trace: &'a Trace) -> Wire<'a> {
        let mut client = Wire::new(Method::Post, self.path, &[]);
        client.stream = Some(Source {
            remaining: self.bytes,
            trace,
            end: self.end,
        });
        client
    }
}

fn exercise_stream(
    req: Request<'_>,
    fixture: Fixture<'_>,
    check: impl Fn(u8, Events<'_, Source<'_>>, &Trace),
) {
    let mut assignment = [0; 512];
    let credentials = owner(destination(), &mut assignment);
    let held = snapshot(&credentials, destination());
    let mut rate = gate();
    let mut body = [0xa5; 8192];
    let mut work = Workspace::default();
    let prepared = ok(req.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut body,
    ));
    assert_eq!(prepared.policy().risk(), Risk::BillableMutation);
    assert!(prepared.read().is_err());
    for mode in 0..3 {
        let mut response = [0xa5; 4096];
        let mut fields = [0xa5; 1024];
        let mut decoder = [0xa5; 2560];
        let mut chunk = alloc::vec![0xa5;fixture.chunk];
        let buffers = ok(StreamBuffers::new(
            Buffers::new(&mut response, &mut fields),
            fixture.framing,
            &mut decoder,
            &mut chunk,
        ));
        let mut digest = [0; 32];
        let mut plan = ok(prepared.confirm(
            confirm(destination(), cost()),
            &mut [0; 16384],
            &mut digest,
            &FixtureDigest,
        ));
        let mut permit = ok(plan.authorize(at()));
        let trace = Trace::default();
        let client = fixture.exchange(&trace);
        let call = ok(permit.begin(at()));
        let events = ok(match mode {
            0 => call.open_blocking(client, &held, &Time, &mut rate, buffers),
            1 => send(call.open_async(client, &held, &Time, &mut rate, buffers)),
            _ => ready(call.open_local(client, &held, &Time, &mut rate, buffers)),
        });
        assert_eq!(permit.delivery(), Delivery::Checked);
        assert!(permit.begin(at()).is_err());
        assert_eq!(trace.reads(), 0);
        assert_eq!(trace.drops(), 0);
        assert_eq!(events.progress().status, StreamStatus::Receiving);
        assert!(response.iter().chain(&fields).all(|b| *b == 0));
        check(mode, events, &trace);
        let mode = match mode {
            0 => "blocking",
            1 => "send",
            2 => "local",
            _ => unreachable!("unknown mode"),
        };
        crate::witness::reviewed(prepared.policy(), mode);
        assert_eq!(trace.drops(), 1);
        assert!(decoder.iter().chain(&chunk).all(|b| *b == 0));
    }
    assert_eq!(rate.observations(), 3);
    assert_eq!(credentials.status().1, CredentialAttemptStatus::Open);
    drop(prepared);
    assert!(body.iter().all(|b| *b == 0));
}

fn next(mode: u8, events: &mut Events<'_, Source<'_>>) -> Result<Option<Event>, Error> {
    fn cooperative<F: Future>(f: F) -> F::Output {
        let mut f = core::pin::pin!(f);
        for _ in 0..128 {
            if let Poll::Ready(value) = f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                return value;
            }
        }
        unreachable!("stalled fixture")
    }
    fn is_send<F: Future + Send>(f: F) -> F {
        f
    }
    match mode {
        0 => events.next_blocking(),
        1 => cooperative(is_send(events.next_async())),
        _ => cooperative(events.next_local()),
    }
}

fn data(mode: u8, events: &mut Events<'_, Source<'_>>) -> EventData {
    let Some(event) = ok(next(mode, events)) else {
        unreachable!()
    };
    assert!(!alloc::format!("{event:?}").contains("private-"));
    event.data
}

fn end(mode: u8, events: &mut Events<'_, Source<'_>>, n: usize, len: usize) {
    assert!(ok(next(mode, events)).is_none());
    assert!(ok(next(mode, events)).is_none());
    assert_eq!(events.progress().status, StreamStatus::Complete);
    assert_eq!(events.progress().events, n);
    assert_eq!(events.progress().bytes, len);
}

#[test]
fn create_audio_transcription_sse() {
    let audio = batch::audio();
    let bytes = alloc::format!(
        "{AUDIO_ONE}event: transcript.text.done\ndata: {{\"type\":\"transcript.text.done\",\"text\":\"private-text\",\"logprobs\":[{{\"token\":\"private-token\",\"bytes\":[97],\"logprob\":-0.1}}],\"usage\":{{\"type\":\"duration\",\"seconds\":1.25}}}}\n\n{DONE}"
    );
    exercise_stream(
        Request::AudioStream(&audio),
        Fixture::new(AUDIO, bytes.as_bytes()),
        |mode, mut events, trace| {
            let EventData::Audio(part) = data(mode, &mut events) else {
                unreachable!()
            };
            assert!(
                part.delta
                    .is_some_and(|v| v.inspect(|s| s == "private-text"))
            );
            assert_eq!(trace.reads(), AUDIO_ONE.len());
            let EventData::Audio(last) = data(mode, &mut events) else {
                unreachable!()
            };
            assert_eq!(last.logprobs.map(|v| v.len()), Some(1));
            assert_eq!(events.progress().usage, Some(StreamUsage::Duration(1.25)));
            end(mode, &mut events, 2, bytes.len());
            assert!(events.progress().full_output());
        },
    );
}

#[test]
fn audio_protocol_completion_does_not_guarantee_a_final_transcript() {
    let bytes = alloc::format!("{AUDIO_ONE}{DONE}");
    exercise_stream(
        Request::AudioStream(&batch::audio()),
        Fixture::new(AUDIO, bytes.as_bytes()),
        |mode, mut events, _| {
            let EventData::Audio(part) = data(mode, &mut events) else {
                unreachable!()
            };
            assert!(part.kind.inspect(|kind| kind == "transcript.text.delta"));
            assert!(part.text.is_none());
            end(mode, &mut events, 1, bytes.len());
            assert!(events.progress().full_output());
        },
    );
}

fn with_usage() -> Chat<'static> {
    let mut req = chat();
    req.options.stream_options = Field::Value(StreamOptions {
        include_usage: Some(true),
    });
    req
}
#[test]
fn create_chat_completion_sse() {
    let bytes = alloc::format!(
        concat!(
            ": comment\r\nretry: 1\r\nid: private-id\r\ndata: {{\"id\":\"a\",\"model\":\"gpt-oss-120b\",\r\n",
            "data: \"object\":\"chat.completion.chunk\",\"created\":2,\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\",\"content\":\"priv\u{e9}\"}},\"finish_reason\":null}}]}}\r\n\r\n",
            "{}",
            "data: {{\"id\":\"a\",\"model\":\"gpt-oss-120b\",\"choices\":[],\"usage\":{{\"prompt_tokens\":3,\"completion_tokens\":1,\"total_tokens\":4}}}}\n\n{}"
        ),
        CHAT_ONE,
        DONE
    );
    exercise_stream(
        Request::ChatStream(&with_usage()),
        Fixture::new(CHAT, bytes.as_bytes()),
        |mode, mut events, trace| {
            let Some(first) = ok(next(mode, &mut events)) else {
                unreachable!()
            };
            assert!(
                first
                    .last_event_id
                    .is_some_and(|t| t.inspect(|s| s == "private-id"))
            );
            let EventData::Chat(chat) = first.data else {
                unreachable!()
            };
            let content = chat
                .choices
                .first()
                .and_then(|c| c.delta.as_ref())
                .and_then(|d| d.content.as_ref());
            assert!(content.is_some_and(|s| s.inspect(|s| s == "priv\u{e9}")));
            assert!(trace.reads() < bytes.len());
            let EventData::Chat(last) = data(mode, &mut events) else {
                unreachable!()
            };
            assert_eq!(
                last.choices.first().and_then(|c| c.finish_reason),
                Some(FinishReason::Stop)
            );
            assert!(events.progress().usage.is_none());
            let EventData::Chat(usage) = data(mode, &mut events) else {
                unreachable!()
            };
            assert!(usage.choices.is_empty());
            assert_eq!(
                events.progress().usage,
                Some(StreamUsage::Tokens {
                    input: 3,
                    output: 1,
                    total: 4
                })
            );
            assert!(!events.progress().full_output());
            end(mode, &mut events, 3, bytes.len());
            assert!(events.progress().full_output());
        },
    );
}

#[test]
fn create_response_sse() {
    let bytes = concat!(
        "data: {\"id\":\"r\",\"model\":\"gpt-oss-120b\",\"status\":\"in_progress\",\"output\":[]}\n\n",
        "data: {\"id\":\"r\",\"object\":\"response\",\"created_at\":1,\"model\":\"gpt-oss-120b\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"private-response\",\"annotations\":[]}]}],\"text\":{\"format\":{\"type\":\"text\"}},\"usage\":{\"input_tokens\":3,\"output_tokens\":2,\"total_tokens\":5}}\n\n",
        "data: [DONE]\n\n"
    );
    let mut fixture = Fixture::new(RESPONSES, bytes.as_bytes());
    fixture.chunk = 1024;
    exercise_stream(
        Request::ResponseStream(&responses()),
        fixture,
        |mode, mut events, trace| {
            let EventData::Response(first) = data(mode, &mut events) else {
                unreachable!()
            };
            assert_eq!(first.status, Some(GenerationStatus::InProgress));
            assert_eq!(trace.reads(), 1);
            let EventData::Response(last) = data(mode, &mut events) else {
                unreachable!()
            };
            assert_eq!(last.output.len(), 1);
            assert_eq!(trace.reads(), 1);
            end(mode, &mut events, 2, bytes.len());
            assert_eq!(trace.reads(), 2);
            assert_eq!(
                events.progress().usage,
                Some(StreamUsage::Tokens {
                    input: 3,
                    output: 2,
                    total: 5
                })
            );
        },
    );
}

#[test]
fn all_events_exchanges() {
    crate::witness::verify(include_str!("events.tsv"), || {
        create_audio_transcription_sse();
        create_chat_completion_sse();
        create_response_sse();
    });
}
