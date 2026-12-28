//! C65 checked replies and C65b WSS selection, without any connector.
use crate::fixture;

use cloud_sdk_scaleway::{
    cockpit::{
        Class, Data, Direction, Logs, Manager, Matcher, Metrics, Request, Rule, RuleGroup, Ruler,
        Rules, Silence, Span, TagScope, Traces, Via, tail,
    },
    endpoint::CockpitKind,
    identity::{ProjectId, ResourceId},
    wire::scalar::Timestamp,
};
use fixture::{BOUNDS, source};

const SPAN: Span = Span {
    start: 1_700_000_000,
    end: 1_700_000_060,
};
const JSON: &str = "application/json";

// An independent byte spelling for RFC 3986 query vs HTML form components.
fn component(value: &str, via: Via) -> String {
    use core::fmt::Write;
    let mut result = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || b"-._".contains(&byte)
            || via == Via::Get && byte == b'~'
            || via == Via::Form && byte == b'*'
        {
            result.push(char::from(byte));
        } else if via == Via::Form && byte == b' ' {
            result.push('+');
        } else {
            write!(result, "%{byte:02X}").expect("String writer");
        }
    }
    result
}

fn selection(tag: u8) -> Option<(Request<'static>, &'static str)> {
    let metric = |query| Request::Metrics(Via::Get, query);
    let request = match tag {
        b'm' => metric(Metrics::Instant {
            query: "up",
            time: SPAN.start,
        }),
        b'M' => metric(Metrics::Range {
            query: "up",
            span: SPAN,
            step: 15,
        }),
        b'x' => metric(Metrics::Exemplars {
            query: "up",
            span: SPAN,
        }),
        b's' => metric(Metrics::Series {
            selectors: &["{job=\"api\"}"],
            span: SPAN,
        }),
        b'n' => metric(Metrics::Labels {
            selectors: &[],
            span: SPAN,
        }),
        b'd' => metric(Metrics::Metadata {
            metric: Some("up"),
            limit: 10,
        }),
        b'b' => metric(Metrics::Build),
        b'f' => metric(Metrics::Federate(&["up"])),
        b'l' => Request::Logs(
            Via::Form,
            Logs::Range {
                query: "{job=\"api\"}",
                span: SPAN,
                step: 15,
                limit: 10,
                direction: Direction::Forward,
            },
        ),
        b't' => Request::Traces(Traces::ById {
            id: "0102030405060708090a0b0c0d0e0f10",
            span: SPAN,
        }),
        b'e' => Request::Traces(Traces::Echo),
        b'T' => Request::Traces(Traces::Search {
            query: "{duration > 1s}",
            span: SPAN,
            limit: 5,
        }),
        b'h' => Request::Traces(Traces::Tags {
            scope: Some(TagScope::Span),
            span: SPAN,
            limit: 10,
            v2: true,
        }),
        b'v' => Request::Traces(Traces::Values {
            tag: "service.name",
            span: SPAN,
            limit: 10,
            v2: true,
        }),
        b'a' => Request::Manager(Manager::Receivers),
        b'c' => Request::Manager(Manager::Config),
        b'u' => Request::Manager(Manager::Status),
        b'g' => Request::Manager(Manager::Groups),
        b'N' => Request::Manager(Manager::Alerts),
        b'i' => Request::Manager(Manager::Silences),
        b'I' => Request::Manager(Manager::Silence(
            ResourceId::new("33333333-2222-4333-8444-555555555555").expect("fixture"),
        )),
        b'S' => Request::Manager(Manager::SetSilence(Silence {
            id: None,
            matchers: &[Matcher {
                name: "job",
                value: "api",
                regex: false,
                equal: true,
            }],
            starts: Timestamp::new(SPAN.start as i64, 0).expect("time"),
            ends: Timestamp::new(SPAN.end as i64, 0).expect("time"),
            author: "operator",
            comment: "maintenance",
        })),
        b'r' => Request::Rules(Ruler::Metrics, Rules::Active),
        b'A' => Request::Rules(Ruler::Metrics, Rules::Alerts),
        b'y' => Request::Rules(Ruler::Metrics, Rules::Groups),
        b'R' => Request::Rules(
            Ruler::Metrics,
            Rules::SetGroup {
                namespace: "ops",
                group: RuleGroup {
                    name: "latency",
                    interval_seconds: 60,
                    rules: &[Rule {
                        name: "latency",
                        class: Class::Record,
                        expression: "up",
                        labels: &[],
                        annotations: &[],
                    }],
                },
            },
        ),
        _ => return None,
    };
    let media = match tag {
        b'f' => "text/plain; version=0.0.4",
        b'e' => "text/plain",
        b'c' | b'y' => "application/yaml",
        _ => JSON,
    };
    Some((request, media))
}

fn query(expression: &str) -> bool {
    let mut buffer = [0xa5; 8192];
    let metric = Metrics::Instant {
        query: expression,
        time: SPAN.start,
    };
    for via in [Via::Get, Via::Form] {
        let Ok(call) = Request::Metrics(via, metric).prepare(
            source(CockpitKind::Metrics),
            BOUNDS,
            &mut buffer,
        ) else {
            return false;
        };
        let params = if via == Via::Get {
            assert!(call.body().is_empty());
            call.target()
                .strip_prefix("/prometheus/api/v1/query?")
                .expect("GET route")
        } else {
            assert_eq!(call.target(), "/prometheus/api/v1/query");
            core::str::from_utf8(call.body()).expect("ASCII form")
        };
        assert_eq!(params.matches('&').count(), 1);
        assert_eq!(
            params,
            format!("query={}&time=1700000000", component(expression, via))
        );
        assert!(!params.contains(['#', ' ', '\r', '\n']));
        drop(call);
        assert!(buffer.iter().all(|v| *v == 0));
    }
    true
}

fn tail_target(expression: &str) -> bool {
    let p = ProjectId::new("11111111-2222-4333-8444-555555555555").expect("project");
    let logs = tail::LogSource::new(source(CockpitKind::Logs), p).expect("log source");
    assert!(tail::LogSource::new(source(CockpitKind::Metrics), p).is_err());
    let mut host = [0; 253];
    let ep = logs.endpoint(&mut host).expect("origin");
    assert_eq!(
        tail::Endpoint::verify(logs, "wss", ep.host(), 443, "/"),
        Ok(ep)
    );
    assert!(tail::Endpoint::verify(logs, "https", ep.host(), 443, "/").is_err());
    let mut buf = [0xa5; 8192];
    let q = tail::Query {
        query: expression,
        delay_for: 1,
        limit: 10,
        start: 1_700_000_000_000_000_000,
    };
    let success = match q.prepare(logs, tail::Limits::default(), &mut buf) {
        Ok(prepared) => {
            let target = prepared.target();
            assert!(target.starts_with(&format!(
                "/loki/api/v1/tail?query={}&",
                component(expression, Via::Get)
            )));
            assert!(target.ends_with("&delay_for=1&limit=10&start=1700000000000000000"));
            assert_eq!(target.matches('&').count(), 3);
            true
        }
        Err(_) => false,
    };
    assert!(buf.iter().all(|b| *b == 0));
    success
}

pub fn exercise(data: &[u8]) -> bool {
    let Some((&tag, body)) = data.split_first() else {
        return false;
    };
    if matches!(tag, b'q' | b'w') {
        let Ok(expr) = core::str::from_utf8(body) else {
            return false;
        };
        return if tag == b'q' {
            query(expr)
        } else {
            tail_target(expr)
        };
    }
    let Some((request, media)) = selection(tag) else {
        return false;
    };
    let spec = request.action().expect("fixed action").descriptor();
    let mut buffer = [0xa5; 1024];
    let call = request
        .prepare(source(spec.kind), BOUNDS, &mut buffer)
        .expect("fixed selection");
    let action = call.action();
    let result = call.decode(spec.status, Some(media), body);
    assert!(buffer.iter().all(|v| *v == 0));
    let Ok(reply) = result else { return false };
    assert_eq!(action, reply.action);
    assert!(matches!(
        (tag, reply.data),
        (b'm' | b'M', Data::Samples(_))
            | (b'x', Data::Exemplars(_))
            | (b's', Data::Series(_))
            | (b'n', Data::Names(_))
            | (b'd', Data::Metadata(_))
            | (b'b', Data::Build(_))
            | (b'l', Data::Streams(_) | Data::Samples(_))
            | (b't', Data::Spans(_))
            | (b'e', Data::Echo)
            | (b'T', Data::Traces(_))
            | (b'h', Data::Scopes(_))
            | (b'v', Data::Tags(_))
            | (b'f', Data::Federation(_))
            | (b'a', Data::Receivers(_))
            | (b'c', Data::ManagerExport(_))
            | (b'u', Data::Status(_))
            | (b'g', Data::Groups(_))
            | (b'N', Data::Notifications(_))
            | (b'i', Data::Silences(_))
            | (b'I', Data::Silence(_))
            | (b'S', Data::SilenceId(_))
            | (b'r', Data::Rules(_))
            | (b'A', Data::Alerts(_))
            | (b'y', Data::RulesExport(_))
            | (b'R', Data::Accepted)
    ));
    for (status, media) in [(spec.status, "image/png"), (429, media)] {
        assert!(
            request
                .prepare(source(spec.kind), BOUNDS, &mut buffer)
                .expect("repeat")
                .decode(status, Some(media), body)
                .is_err()
        );
        assert!(buffer.iter().all(|v| *v == 0));
    }
    true
}
