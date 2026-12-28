//! C72-C74 public, pre-authorization codecs. No model or object is contacted.
use cloud_sdk::{Method, transport::RequestTarget};
use cloud_sdk_scaleway::{
    endpoint::GenerativePath,
    generative::*,
    identity::{BucketName, ProjectId, Region},
};
use serde_json::Value;

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const LIMITS: Limits = Limits {
    request: 8192,
    response: 4096,
    output_tokens: 512,
};
const MODEL: LanguageModel<'static> = LanguageModel {
    id: "gpt-oss-120b",
    max_output: 256,
    vision: true,
    audio: true,
    functions: true,
    structured: true,
    reasoning: true,
};

fn project() -> ProjectId<'static> {
    ProjectId::new(PROJECT).expect("fixture")
}

fn review(request: Request<'_>, path: &str, stream: bool, check: impl FnOnce(&[u8])) -> bool {
    let mut work = Workspace::default();
    let mut storage = [0xa5; LIMITS.request];
    let length = match request.prepare(
        project(),
        GenerativePath::Project,
        LIMITS,
        &mut work,
        &mut storage,
    ) {
        Ok(prepared) => Some(
            prepared
                .review(|r| {
                    assert_eq!(r.method(), Method::Post);
                    assert_eq!(r.target().as_str(), format!("/{PROJECT}/v1/{path}"));
                    assert_eq!(
                        r.headers().get("accept").map(|v| v.value().as_str()),
                        Some(if stream {
                            "text/event-stream"
                        } else {
                            "application/json"
                        })
                    );
                    let media = if path == "audio/transcriptions" {
                        "multipart/form-data; boundary=fixture"
                    } else {
                        "application/json"
                    };
                    assert_eq!(
                        r.headers().get("content-type").map(|v| v.value().as_str()),
                        Some(media)
                    );
                    assert!(!r.body().is_empty() && r.body().len() <= LIMITS.request);
                    check(r.body());
                    r.body().len()
                })
                .expect("reviewable bytes"),
        ),
        Err(_) => None,
    };
    assert!(storage.iter().all(|&b| b == 0));
    let Some(n) = length else { return false };
    storage.fill(0xa5);
    assert!(
        request
            .prepare(
                project(),
                GenerativePath::Project,
                Limits {
                    request: n - 1,
                    ..LIMITS
                },
                &mut work,
                &mut storage
            )
            .is_err()
    );
    assert!(storage.iter().all(|&b| b == 0));
    true
}

fn chat(selector: u8, text: &str) -> bool {
    let mut options = ChatOptions::default();
    let stream = selector == b'c';
    let prompt = if selector == b's' {
        let Ok(schema) = Schema::new(text) else {
            return false;
        };
        options.response_format = Some(Format::JsonSchema {
            name: "result",
            description: None,
            schema,
            strict: Field::Value(true),
        });
        "fixture"
    } else {
        text
    };
    let messages = [Message::User(Content::Text(prompt))];
    let input = Chat {
        model: MODEL,
        messages: &messages,
        options,
    };
    let req = if stream {
        Request::ChatStream(&input)
    } else {
        Request::Chat(&input)
    };
    review(req, "chat/completions", stream, |body| {
        if selector == b's' {
            assert!(body.windows(text.len()).any(|part| part == text.as_bytes()));
        }
        let doc = match serde_json::from_slice::<Value>(body) {
            Ok(doc) => doc,
            Err(err) => {
                // The two number readers can round differently near the finite f64 boundary.
                assert!(selector == b's' && err.to_string().starts_with("number out of range"));
                return;
            }
        };
        assert_eq!(doc["messages"][0]["content"].as_str(), Some(prompt));
        assert_eq!(doc["model"], MODEL.id);
        assert_eq!(doc["stream"].as_bool().unwrap_or_default(), stream);
        if selector == b's' {
            let nested = &doc["response_format"]["json_schema"];
            assert_eq!(nested["strict"], true);
            assert_eq!(
                nested["schema"],
                serde_json::from_str::<Value>(text).expect("embedded schema")
            );
        }
    })
}

fn responses(tag: u8, text: &str) -> bool {
    let part = match tag {
        b'i' => InputPart::Image(text, Detail::Auto),
        b'f' => InputPart::FileData(text, Some("fixture.txt")),
        _ => InputPart::Text(text),
    };
    let messages = [InputMessage {
        role: InputRole::User,
        content: &[part],
        status: None,
    }];
    let input = ResponseRequest {
        model: MODEL,
        input: Input::Messages(&messages),
        options: ResponseOptions::default(),
    };
    review(Request::ResponseStream(&input), "responses", true, |body| {
        let doc = serde_json::from_slice::<Value>(body).expect("responses");
        assert_eq!(doc["stream"], true);
        let field = match tag {
            b'i' => "image_url",
            b'f' => "file_data",
            _ => "text",
        };
        assert_eq!(doc["input"][0]["content"][0][field], text);
    })
}

fn embedding(text: &str) -> bool {
    let vector = EmbeddingRequest {
        model: "vector",
        full_dimensions: 2,
        matryoshka: false,
        dimensions: None,
        input: EmbeddingInput::Text(text),
        encoding_format: None,
    };
    review(Request::Embedding(&vector), "embeddings", false, |body| {
        let doc = serde_json::from_slice::<Value>(body).expect("embedding");
        assert_eq!(doc["input"], text);
        assert_eq!(doc["model"], "vector");
    })
}

fn rerank(text: &str) -> bool {
    let rank = RerankRequest {
        model: "rank",
        query: text,
        documents: &["one", "two"],
        top_n: Some(1),
    };
    review(Request::Rerank(&rank), "rerank", false, |body| {
        let doc = serde_json::from_slice::<Value>(body).expect("rerank");
        assert_eq!(doc["query"], text);
        assert_eq!(doc["documents"], serde_json::json!(["one", "two"]));
        assert_eq!(doc["top_n"], 1);
    })
}

fn batch(url: &str) -> bool {
    let mut host = [0; 512];
    let file = StorageFile::new(
        project(),
        Region::FrPar,
        BucketName::new("fixture").expect("bucket"),
        RequestTarget::new("/input.jsonl").expect("object"),
        url,
        &mut host,
    );
    let Ok(input_file_id) = file else {
        return false;
    };
    assert_eq!(url, "https://fixture.s3.fr-par.scw.cloud/input.jsonl");
    let input = CreateBatch {
        input_file_id,
        endpoint: BatchEndpoint::Chat,
        completion_window: CompletionWindow::Day,
        output_expires_after: None,
    };
    review(Request::CreateBatch(&input), "batches", false, |body| {
        let doc = serde_json::from_slice::<Value>(body).expect("batch request");
        assert_eq!(doc["input_file_id"], url);
        assert_eq!(doc["completion_window"], "24h");
        assert_eq!(doc["endpoint"], "/v1/chat/completions");
    })
}

fn audio(bytes: &[u8]) -> bool {
    let audio = Audio {
        boundary: "fixture",
        filename: "sound.wav",
        file: bytes,
        max_file_bytes: 4096,
        model: "transcriber",
        language: Some("fr"),
        prompt: None,
        response_format: Some(AudioFormat::Json),
        stream: None,
        temperature: None,
    };
    review(
        Request::AudioStream(&audio),
        "audio/transcriptions",
        true,
        |body| {
            assert!(!bytes.is_empty() && bytes.len() <= 4096);
            let mut file = b"filename=\"sound.wav\"\r\nContent-Type: audio/wav\r\n\r\n".to_vec();
            file.extend_from_slice(bytes);
            file.extend_from_slice(b"\r\n--fixture");
            assert!(body.windows(file.len()).any(|v| v == file));
            assert!(body.ends_with(b"--fixture--\r\n"));
        },
    )
}

pub fn exercise(data: &[u8]) -> bool {
    let Some((&tag, payload)) = data.split_first() else {
        return false;
    };
    if tag == b'a' {
        return audio(payload);
    }
    let Ok(text) = core::str::from_utf8(payload) else {
        return false;
    };
    match tag {
        b'b' => batch(text),
        b'r' | b'i' | b'f' => responses(tag, text),
        b'e' => embedding(text),
        b'k' => rerank(text),
        b'q' | b's' | b'c' => chat(tag, text),
        _ => false,
    }
}
