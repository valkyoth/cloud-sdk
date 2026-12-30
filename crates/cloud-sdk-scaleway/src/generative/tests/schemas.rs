use super::*;
use serde_json::{Value, json};

fn encoded(request: Request<'_>) -> Result<Value, Error> {
    let mut work = Workspace::default();
    let mut storage = [0xa5; 8192];
    let prepared = request.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut storage,
    )?;
    let result = prepared.review(|req| ok(serde_json::from_slice::<Value>(req.body())))?;
    drop(prepared);
    assert!(storage.iter().all(|b| *b == 0));
    Ok(result)
}

#[test]
fn chat_has_exact_nullable_fields_function_shape_and_multimodal_content() {
    let params = ok(Schema::new(r#"{"type":"object"}"#));
    let functions = [Function {
        name: "lookup",
        parameters: Some(params),
        description: Some("demo"),
        strict: Field::Value(false),
    }];
    let tools = Tools {
        functions: Some(&functions),
        parallel: Some(false),
        choice: Some(ToolChoice::Function("lookup")),
    };
    let calls = [PriorCall {
        id: "one",
        name: "lookup",
        arguments: params,
    }];
    let messages = [
        Message::System(Content::Text("system")),
        Message::User(Content::Parts(&[
            ChatPart::Text("a\"b"),
            ChatPart::Image("https://media.example/p"),
            ChatPart::Audio("YQ==", AudioEncoding::Wav),
        ])),
        Message::Assistant(Content::Text("reply")),
        Message::Calls(&calls),
        Message::Tool("one", Content::Text("private-prompt")),
    ];
    let req = Chat {
        model: LANGUAGE,
        messages: &messages,
        options: ChatOptions {
            max_completion_tokens: Field::Value(200),
            max_tokens: Field::Absent,
            logit_bias: Field::Value(Bias(&[(123, -100), (8, 100)])),
            frequency_penalty: Field::Value(0.1),
            logprobs: Field::Value(true),
            n: Field::Value(2),
            presence_penalty: Field::Null,
            reasoning_effort: Some(ChatEffort::Low),
            response_format: Some(Format::JsonSchema {
                name: "result",
                description: None,
                schema: params,
                strict: Field::Value(true),
            }),
            seed: Field::Value(i64::MIN),
            stop: Field::Value(Stop::Any(&["!", "?"])),
            stream: Field::Value(false),
            stream_options: Field::Null,
            temperature: Field::Value(2.),
            tools,
            top_logprobs: Field::Value(20),
            top_p: Field::Value(1.),
        },
    };
    let actual = ok(encoded(Request::Chat(&req)));
    assert_eq!(
        actual,
        json!({
            "model":"gpt-oss-120b","messages":[{"role":"system","content":"system"},
            {"role":"user","content":[{"type":"text","text":"a\"b"},{"type":"image_url","image_url":{"url":"https://media.example/p"}},
            {"type":"input_audio","input_audio":{"data":"YQ==","format":"wav"}}]},
            {"role":"assistant","content":"reply"},
            {"role":"assistant","tool_calls":[{"id":"one","type":"function","function":{"name":"lookup","arguments":"{\"type\":\"object\"}"}}]},
            {"role":"tool","tool_call_id":"one","content":"private-prompt"}],
            "max_completion_tokens":200,"frequency_penalty":0.1,"logit_bias":{"123":-100,"8":100},"logprobs":true,"n":2,
            "presence_penalty":null,"reasoning_effort":"low","response_format":{"type":"json_schema","json_schema":{"name":"result","schema":{"type":"object"},"strict":true}},
            "seed":i64::MIN,"stop":["!","?"],"stream":false,"stream_options":null,"temperature":2.0,"tools":[{"type":"function",
            "function":{"name":"lookup","description":"demo","parameters":{"type":"object"},"strict":false}}],
            "tool_choice":{"type":"function","function":{"name":"lookup"}},"parallel_tool_calls":false,"top_logprobs":20,"top_p":1.0
        })
    );
}

#[test]
fn responses_serialize_only_supported_fields_and_explicit_references() {
    let schema = ok(Schema::new("{}"));
    let functions = [Function {
        name: "f",
        description: Some("demo"),
        parameters: Some(schema),
        strict: Field::Null,
    }];
    let parts = [
        InputPart::Text("hi"),
        InputPart::Image("data:image/png;base64,YQ==", Detail::Auto),
        InputPart::FileUrl("https://media.example/doc", None),
        InputPart::FileData("YQ==", Some("doc.txt")),
    ];
    let messages = [InputMessage {
        role: InputRole::Developer,
        content: &parts,
        status: Some(InputStatus::Completed),
    }];
    let mut req = ResponseRequest {
        model: LANGUAGE,
        input: Input::Messages(&messages),
        options: ResponseOptions {
            effort: Some(Effort::High),
            format: Some(Format::JsonSchema {
                name: "out",
                description: Some("result"),
                schema,
                strict: Field::Value(true),
            }),
            max_output_tokens: Field::Value(4),
            store: Some(false),
            stream: Field::Null,
            temperature: Field::Value(0.),
            tools: Tools {
                functions: Some(&functions),
                choice: Some(ToolChoice::Auto),
                parallel: Some(true),
            },
            top_p: Field::Null,
            truncation: Field::Value(Truncation::Disabled),
            ..Default::default()
        },
    };
    let actual = ok(encoded(Request::Response(&req)));
    assert_eq!(
        actual.pointer("/input/0/content/3/filename"),
        Some(&json!("doc.txt"))
    );
    assert_eq!(actual.pointer("/tools/0/name"), Some(&json!("f")));
    assert_eq!(actual.pointer("/text/format/schema"), Some(&json!({})));
    req.options.instructions = Field::Value("forbidden");
    assert_eq!(encoded(Request::Response(&req)), Err(Error::Unsupported));
    req.options.instructions = Field::Absent;
    req.options.store = Some(true);
    assert!(encoded(Request::Response(&req)).is_err());
    req.options.store = None;
    req.options.top_logprobs = Field::Value(2);
    assert!(encoded(Request::Response(&req)).is_err());
}

#[test]
fn invalid_options_never_prepare() {
    use Field::Value as V;
    assert!(Schema::new(r#"{"a":1,"\u0061":2}"#).is_err());
    assert!(Schema::new("[]").is_err());
    for options in [
        ChatOptions {
            max_tokens: V(9),
            max_completion_tokens: V(5),
            ..Default::default()
        },
        ChatOptions {
            max_completion_tokens: V(257),
            ..Default::default()
        },
        ChatOptions {
            logit_bias: V(Bias(&[(0, 101)])),
            ..Default::default()
        },
        ChatOptions {
            logit_bias: V(Bias(&[(0, 1), (0, 2)])),
            ..Default::default()
        },
        ChatOptions {
            top_logprobs: V(2),
            ..Default::default()
        },
        ChatOptions {
            temperature: V(f64::NAN),
            ..Default::default()
        },
        ChatOptions {
            top_p: V(1.1),
            ..Default::default()
        },
        ChatOptions {
            n: V(3),
            ..Default::default()
        },
        ChatOptions {
            stream: V(true),
            ..Default::default()
        },
        ChatOptions {
            reasoning_effort: Some(ChatEffort::None),
            ..Default::default()
        },
        ChatOptions {
            stop: V(Stop::Any(&["a", "b", "c", "d", "e"])),
            ..Default::default()
        },
    ] {
        assert!(encoded(Request::Chat(&Chat { options, ..chat() })).is_err());
    }
    for message in [
        Message::System(Content::Parts(&[ChatPart::Image(
            "https://fixture.example/x",
        )])),
        Message::User(Content::Parts(&[ChatPart::Image(
            "https://account@fixture.example/x",
        )])),
        Message::User(Content::Parts(&[ChatPart::Audio(
            "123!",
            AudioEncoding::Mp3,
        )])),
        Message::Calls(&[]),
    ] {
        assert!(
            encoded(Request::Chat(&Chat {
                messages: &[message],
                ..chat()
            }))
            .is_err()
        );
    }
    assert!(
        encoded(Request::Embedding(&EmbeddingRequest {
            dimensions: Some(1),
            ..embedding()
        }))
        .is_err()
    );
    assert!(
        encoded(Request::Rerank(&RerankRequest {
            top_n: Some(3),
            ..rerank()
        }))
        .is_err()
    );
}

#[test]
fn float_embeddings_must_fit_the_response_value_budget_before_dispatch() {
    let mut req = EmbeddingRequest {
        full_dimensions: 1024,
        input: EmbeddingInput::Many(&["x"; 32]),
        ..embedding()
    };
    for format in [None, Some(Encoding::Float)] {
        req.encoding_format = format;
        assert_eq!(encoded(Request::Embedding(&req)), Err(Error::Limit));
    }
    req.encoding_format = Some(Encoding::Base64);
    ok(encoded(Request::Embedding(&req)));

    req.encoding_format = None;
    req.full_dimensions = 8192;
    req.matryoshka = true;
    req.input = EmbeddingInput::Many(&["x"; 4]);
    // Four rows with 8184 coordinates plus row and envelope overhead fit exactly.
    req.dimensions = Some(8184);
    ok(encoded(Request::Embedding(&req)));
    req.dimensions = Some(8185);
    assert_eq!(encoded(Request::Embedding(&req)), Err(Error::Limit));
}

#[test]
fn only_length_limited_chat_preserves_unvalidated_tool_arguments() {
    let fragment = r#"{"query":"private-"#;
    for (reason, name) in [
        ("length", "lookup"),
        ("length", "bad name"),
        ("tool_calls", "lookup"),
        ("stop", "lookup"),
    ] {
        let body = ok(serde_json::to_vec(&json!({
            "object":"chat.completion", "id":"c", "model":LANGUAGE.id,
            "choices":[{"index":0, "finish_reason":reason,
                "message":{"role":"assistant", "tool_calls":[
                    {"id":"one","type":"function","function":{"name":name,"arguments":fragment}}
                ]}
            }],
            "usage":{"total_tokens":8,"completion_tokens":3,"prompt_tokens":5}
        })));
        let wire = Wire::new(Method::Post, "/v1/chat/completions", &body);
        let result = checked_billable(Request::Chat(&chat()), &wire, &mut gate(), 0);
        if reason == "length" && name == "lookup" {
            let Reply::Chat(reply) = ok(result) else {
                unreachable!()
            };
            let Some(choice) = reply.choices.first() else {
                unreachable!()
            };
            assert_eq!(choice.finish_reason, FinishReason::Length);
            assert_eq!(reply.usage.map(|u| u.total_tokens), Some(8));
            let call = choice
                .message
                .tool_calls
                .as_ref()
                .and_then(|calls| calls.first());
            assert!(call.is_some_and(|c| c.function.arguments.inspect(|s| s == fragment)));
        } else {
            assert!(matches!(result, Err(f) if *f.error() == Error::Schema));
        }
    }
}

#[test]
fn typed_tool_output_and_vector_validation() {
    let body=br#"{"object":"chat.completion","id":"c","model":"gpt-oss-120b","choices":[{"index":0,"message":{"role":"assistant","content":null,"tool_calls":[{"id":"one","type":"function","function":{"name":"lookup","arguments":"{}"}}]},"logprobs":{"content":[{"token":"x","logprob":-0.1,"bytes":[120],"top_logprobs":[{"token":"y","bytes":null,"logprob":-2}]}],"refusal":null},"finish_reason":"tool_calls"}]}"#;
    exercise(
        Request::Chat(&chat()),
        &Wire::new(Method::Post, "/v1/chat/completions", body),
        Risk::BillableMutation,
        |r| {
            let Reply::Chat(result) = r else {
                unreachable!()
            };
            assert_eq!(
                result.choices.first().map(|c| c.finish_reason),
                Some(FinishReason::ToolCalls)
            );
        },
    );
    let b64 = EmbeddingRequest {
        encoding_format: Some(Encoding::Base64),
        ..embedding()
    };
    let raw=br#"{"object":"list","model":"vector","data":[{"index":0,"object":"embedding","embedding":"AACAPwAAAMA="}]}"#;
    exercise(
        Request::Embedding(&b64),
        &Wire::new(Method::Post, "/v1/embeddings", raw),
        Risk::BillableMutation,
        |r| {
            let Reply::Embeddings(e) = r else {
                unreachable!()
            };
            assert_eq!(
                e.data.first().and_then(|v| v.embedding.coordinate(1)),
                Some(-2.)
            );
        },
    );
    use super::super::reply::Parse;
    for raw in [
        b"[1e100]".as_slice(),
        br#""AACAfw==""#,
        br#""AA==""#,
        b"[]",
        b"[null]",
    ] {
        assert!(Vector::parse(&ok(crate::wire::json::decode(raw, 32))).is_err());
    }
}
