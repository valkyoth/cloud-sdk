//! Shared synthetic loopback fixtures for the three transfer executors.

use crate::test_server::TestServer;
use cloud_sdk::{Method, transport::*};
use std::{format, string::String, time::Duration, vec::Vec};

pub(crate) fn ok<T, E: core::fmt::Debug>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|e| unreachable!("unexpected fixture error: {e:?}"))
}

pub(crate) fn empty_entity(method: Method) -> TransportRequest<'static> {
    let path = match method {
        Method::Post => "/objects/uploads/",
        Method::Put => "/objects/uploads/123?_state=fixture&digest=sha256%3Aabc",
        _ => "/objects/123",
    };
    TransportRequest::new(method, ok(RequestTarget::new(path)))
}

pub(crate) fn check_empty_wire(server: &TestServer, method: Method, authorized: bool) {
    let bytes = ok(server.request.recv_timeout(Duration::from_secs(2))).bytes;
    let wire = ok(core::str::from_utf8(&bytes));
    let (head, body) = ok(wire.split_once("\r\n\r\n").ok_or(()));
    assert!(head.starts_with(&format!(
        "{} /v1{} HTTP/1.1\r\n",
        method.as_str(),
        empty_entity(method).target().as_str(),
    )));
    let values = |name: &str| {
        head.lines()
            .filter_map(|line| line.split_once(": "))
            .filter_map(|(key, value)| key.eq_ignore_ascii_case(name).then_some(value))
            .collect::<Vec<_>>()
    };
    if matches!(method, Method::Post | Method::Put) {
        assert_eq!(values("content-length"), ["0"]);
    } else {
        assert!(values("content-length").is_empty());
    }
    if authorized {
        assert_eq!(values("authorization"), ["Bearer fixture"]);
    } else {
        assert!(values("authorization").is_empty());
    }
    assert!(values("transfer-encoding").is_empty());
    assert!(body.is_empty());
}

pub(crate) fn origin(client: &impl BoundTransport) -> EndpointIdentity<'_> {
    let identity = ok(client.endpoint_identity());
    ok(EndpointIdentity::new(
        EndpointScheme::Https,
        identity.host(),
        identity.effective_port(),
        identity.base_path(),
    ))
}

const SIGNED: &str = "AWS4-HMAC-SHA256 Credential=fixture, SignedHeaders=host;x-amz-date;x-amz-security-token, Signature=fixture";

pub(crate) const AUTH: [&str; 5] = [
    SIGNED,
    "Basic Zml4dHVyZQ==",
    "Bearer fixture",
    "product-fixture",
    "named-fixture",
];

pub(crate) fn fields(value: &str) -> [RequestHeader<'static>; 3] {
    let (a, b) = if value == SIGNED {
        (
            ok(RequestHeader::new("x-amz-date", "20260601T010000Z")),
            ok(RequestHeader::sensitive(
                "x-amz-security-token",
                "session-fixture",
            )),
        )
    } else {
        (
            ok(RequestHeader::new("accept-encoding", "identity")),
            ok(RequestHeader::new("x-meta", "fixture")),
        )
    };
    [
        a,
        b,
        ok(RequestHeader::new(
            "content-type",
            "application/octet-stream",
        )),
    ]
}

pub(crate) fn transfer<'a>(
    expected: EndpointIdentity<'a>,
    fields: &'a [RequestHeader<'a>],
    value: &'a str,
    method: Method,
    framing: StreamFraming,
) -> PreparedTransfer<'a> {
    let request = TransportRequest::new(method, ok(RequestTarget::new("/object?part=1")))
        .with_headers(ok(RequestHeaders::new(fields)));
    let auth = if value == "named-fixture" {
        TransferAuthorization::Named {
            name: "X-Auth-Token",
            value: ok(HeaderValue::new(value)),
        }
    } else {
        TransferAuthorization::Authorization(ok(HeaderValue::new(value)))
    };
    let (kind, mode) = if method == Method::Get {
        (StreamKind::FiniteDownload, StreamSinkMode::Transactional)
    } else {
        (StreamKind::FiniteUpload, StreamSinkMode::Direct)
    };
    let limits = ok(StreamLimits::new(8, 2, 8, 32, 2));
    let prepared = ok(PreparedTransfer::new(
        expected,
        request,
        auth,
        ok(StreamPolicy::new(kind, framing, mode, limits)),
    ));
    let debug = format!("{prepared:?} {auth:?}");
    assert!(!debug.contains("fixture"));
    assert!(!debug.contains(value));
    prepared
}

pub(crate) fn get(client: &impl BoundTransport) -> PreparedTransfer<'_> {
    transfer(
        origin(client),
        &[],
        "Bearer fixture",
        Method::Get,
        StreamFraming::ExecutorOwned,
    )
}

pub(crate) fn verify_wire(server: &TestServer, method: Method, value: &str) {
    let wire = ok(String::from_utf8(
        ok(server.request.recv_timeout(Duration::from_secs(2))).bytes,
    ));
    let (head, body) = wire
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| unreachable!());
    assert!(head.starts_with(&format!(
        "{} /v1/object?part=1 HTTP/1.1\r\n",
        method.as_str()
    )));
    let authority = server
        .endpoint
        .trim_start_matches("http://")
        .trim_end_matches("/v1");
    let mut credentials = Vec::new();
    let mut encodings = Vec::new();
    let mut hosts = Vec::new();
    for (name, field) in head.lines().filter_map(|line| line.split_once(": ")) {
        match name {
            "authorization" | "x-auth-token" => credentials.push((name, field)),
            "accept-encoding" => encodings.push(field),
            "host" => hosts.push(field),
            "cookie" | "proxy-authorization" | "transfer-encoding" => unreachable!(),
            _ => {}
        }
    }
    let name = if value == "named-fixture" {
        "x-auth-token"
    } else {
        "authorization"
    };
    assert_eq!(credentials, [(name, value)]);
    assert_eq!(encodings, ["identity"]);
    assert_eq!(hosts, [authority]);
    if value == SIGNED {
        assert!(
            head.lines()
                .any(|line| line == "x-amz-security-token: session-fixture")
        );
        assert!(
            head.lines()
                .any(|line| line == "x-amz-date: 20260601T010000Z")
        );
    }
    if method == Method::Get {
        assert!(body.is_empty());
    } else {
        let lengths = head
            .lines()
            .filter_map(|s| s.strip_prefix("content-length: "))
            .collect::<Vec<_>>();
        assert_eq!(lengths, ["6"]);
        if method == Method::Patch {
            assert!(head.lines().any(|line| line == "content-range: 8-13"));
            assert!(
                head.lines()
                    .any(|line| line == "content-type: application/octet-stream")
            );
        }
        assert_eq!(body, "abcdef");
    }
}

pub(crate) fn ranged_fields() -> [RequestHeader<'static>; 3] {
    [
        ok(RequestHeader::new("accept-encoding", "identity")),
        ok(RequestHeader::new(
            "content-type",
            "application/octet-stream",
        )),
        ok(RequestHeader::new("content-range", "8-13")),
    ]
}

pub(crate) struct Source {
    pub(crate) bytes: &'static [u8],
    pub(crate) reads: usize,
}

impl Source {
    pub(crate) const fn new() -> Self {
        Self {
            bytes: b"abcdef",
            reads: 0,
        }
    }
}

impl BlockingStreamSource for Source {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, ()> {
        assert!(output.len() <= 2);
        self.reads = self.reads.checked_add(1).ok_or(())?;
        if self.bytes.is_empty() {
            return Ok(StreamRead::End);
        }
        let n = output.len().min(self.bytes.len());
        output
            .get_mut(..n)
            .ok_or(())?
            .copy_from_slice(self.bytes.get(..n).ok_or(())?);
        self.bytes = self.bytes.get(n..).ok_or(())?;
        Ok(StreamRead::Chunk(n))
    }
}

#[derive(Default)]
pub(crate) struct Sink {
    pub(crate) staged: Vec<u8>,
    pub(crate) visible: Vec<u8>,
    pub(crate) commits: usize,
    pub(crate) aborts: Vec<StreamPartialState>,
    pub(crate) fault: Option<&'static str>,
}

impl Sink {
    pub(crate) fn verify(&self, outcome: StreamOutcome, scratch: &[u8]) {
        assert_eq!(outcome.state(), StreamState::Complete);
        assert_eq!(outcome.progress().bytes(), 6);
        assert_eq!(self.visible, b"abcdef");
        assert_eq!(self.commits, 1);
        assert!(self.staged.is_empty() && self.aborts.is_empty());
        assert!(scratch.iter().all(|b| *b == 0));
    }

    pub(crate) fn rolled_back(&self, partial: StreamPartialState, scratch: &[u8]) {
        assert_eq!(self.aborts, [partial]);
        assert!(self.staged.is_empty() && self.visible.is_empty());
        assert!(scratch.iter().all(|b| *b == 0));
    }
}

impl BlockingStreamSink for Sink {
    type Error = &'static str;
    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, Self::Error> {
        assert!(input.len() <= 2);
        match self.fault {
            Some("zero") => return Ok(0),
            Some("overflow") => return Ok(usize::MAX),
            Some("write") => return Err("fixture write failure"),
            _ => {}
        }
        self.staged.push(*input.first().ok_or("empty")?);
        Ok(1)
    }
    fn commit(&mut self) -> Result<(), Self::Error> {
        self.commits = self.commits.checked_add(1).ok_or("overflow")?;
        if self.fault == Some("commit") {
            return Err("fixture commit failure");
        }
        self.visible = core::mem::take(&mut self.staged);
        Ok(())
    }
    fn abort(&mut self, partial: StreamPartialState) {
        self.aborts.push(partial);
        self.staged.clear();
    }
}
