use super::*;

fn json(request: Request<'_>, data: &str) -> Result<Response, Error> {
    let mut storage = [0; 4096];
    prepared(request, &mut storage).decode(200, Some("application/json"), data.as_bytes())
}

const INSTANT: Request<'static> = Request::Metrics(
    Via::Get,
    Metrics::Instant {
        query: "up",
        time: SPAN.start,
    },
);

#[test]
fn separate_canonical_and_form_encoding() {
    let mut storage = [0xa5; 512];
    let metric = Metrics::Instant {
        query: r#"up{job="a &b+%"}"#,
        time: SPAN.start,
    };
    {
        let p = prepared(Request::Metrics(Via::Get, metric), &mut storage);
        assert_eq!(
            p.target(),
            "/prometheus/api/v1/query?query=up%7Bjob%3D%22a%20%26b%2B%25%22%7D&time=1700000000"
        );
        assert!(p.body().is_empty());
        assert_eq!(p.content_type(), None);
        assert!(!format!("{p:?}").contains("job"));
    }
    assert_eq!(storage, [0; 512]);
    {
        let p = prepared(Request::Metrics(Via::Form, metric), &mut storage);
        assert_eq!(p.target(), "/prometheus/api/v1/query");
        assert_eq!(p.content_type(), Some("application/x-www-form-urlencoded"));
        assert_eq!(
            p.body(),
            b"query=up%7Bjob%3D%22a+%26b%2B%25%22%7D&time=1700000000"
        );
    }
    {
        let p = prepared(
            Request::Metrics(Via::Get, Metrics::Federate(&["up", "job:active"])),
            &mut storage,
        );
        assert_eq!(
            p.target(),
            "/federate?match%5B%5D=up&match%5B%5D=job%3Aactive"
        );
    }
    let p = prepared(
        Request::Logs(
            Via::Form,
            Logs::Values {
                label: "job",
                selector: None,
                span: SPAN,
            },
        ),
        &mut storage,
    );
    assert_eq!(p.target(), "/loki/api/v1/label/job/values");
    assert_eq!(
        p.body(),
        b"start=1700000000000000000&end=1700000060000000000"
    );
}

#[test]
fn inputs_constrained_by_route_scope_interval_and_cardinality() {
    let mut storage = [5; 1024];
    let metrics = source(CockpitKind::Metrics);
    for metric in [
        Metrics::Series {
            selectors: &[],
            span: SPAN,
        },
        Metrics::Series {
            selectors: &["up", "up"],
            span: SPAN,
        },
        Metrics::Range {
            query: "up",
            span: SPAN,
            step: 0,
        },
        Metrics::Range {
            query: "up",
            span: Span {
                start: 0,
                end: u64::MAX,
            },
            step: 1,
        },
        Metrics::Range {
            query: "up",
            span: Span {
                start: 0,
                end: 90_000,
            },
            step: 60,
        },
        Metrics::Range {
            query: "up",
            span: Span {
                start: 0,
                end: 5000,
            },
            step: 1,
        },
        Metrics::Instant {
            query: "bad\nquery",
            time: SPAN.start,
        },
        Metrics::Values {
            label: "../bad",
            selectors: &[],
            span: SPAN,
        },
        Metrics::Metadata {
            metric: None,
            limit: 1001,
        },
    ] {
        assert!(
            Request::Metrics(Via::Get, metric)
                .prepare(metrics, bounds(), &mut storage)
                .is_err()
        );
    }
    assert_eq!(storage, [5; 1024]);
    assert!(matches!(
        Request::Metrics(Via::Form, Metrics::Build).prepare(metrics, bounds(), &mut storage),
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        Request::Rules(Ruler::LegacyLogs, Rules::Alerts).action(),
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        INSTANT.prepare(source(CockpitKind::Logs), bounds(), &mut storage),
        Err(Error::Scope)
    ));
    assert!(matches!(
        INSTANT.prepare(metrics, bounds(), &mut [0; 16]),
        Err(Error::Limit)
    ));
    let trace = source(CockpitKind::Traces);
    for tag in [
        ".",
        "..",
        "tag%2Fvalues",
        "x/y",
        "X?tenant=z",
        "a#b",
        "host:port",
    ] {
        let request = Request::Traces(Traces::Values {
            tag,
            span: SPAN,
            limit: 4,
            v2: true,
        });
        assert!(request.prepare(trace, bounds(), &mut storage).is_err());
    }
    assert!(
        Request::Traces(Traces::ById {
            id: "00000000000000000000000000000000",
            span: SPAN
        })
        .prepare(trace, bounds(), &mut storage)
        .is_err()
    );
    assert!(
        Source::new(
            ok(ProjectId::new(PROJECT)),
            Region::ItMil,
            CockpitKind::Logs,
            ok(ResourceId::new(SOURCE))
        )
        .is_err()
    );
}

#[test]
fn bounded_metric_envelopes_histograms_and_warnings() -> Result<(), Error> {
    let reply = json(
        INSTANT,
        r#"{"status":"success","warnings":["sensitive"],"data":{"resultType":"vector","result":[{"metric":{"job":"api"},"histogram":[1700000000,{"count":"164","sum":"1.0","buckets":[[0,"0","1","164"]]}]}]}}"#,
    )?;
    assert!(!format!("{reply:?}").contains("sensitive"));
    assert_eq!(reply.notices.len(), 1);
    let Data::Samples(Samples::Vector(rows)) = reply.data else {
        unreachable!()
    };
    assert_eq!(
        rows.first()
            .and_then(|r| r.histograms.first())
            .map(|h| h.buckets.len()),
        Some(1)
    );
    for malformed in [
        r#"{"status":"error","error":"private"}"#,
        r#"{"status":"success","status":"success","data":{}}"#,
        r#"{"status":"success","data":{"resultType":"streams","result":[]}}"#,
        r#"{"status":"success","data":{"resultType":"scalar","result":[1,"not-a-number"]}}"#,
        r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"7"],"histogram":[1,{"count":"1","sum":"7"}]}]}}"#,
    ] {
        assert!(json(INSTANT, malformed).is_err());
    }
    let body=br#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"7"]},{"metric":{},"value":[1,"8"]}]}}"#;
    for bounds in [
        Bounds {
            response_bytes: 8,
            ..bounds()
        },
        Bounds {
            items: 1,
            ..bounds()
        },
        Bounds {
            points: 1,
            ..bounds()
        },
    ] {
        let mut storage = [0; 512];
        let request = INSTANT.prepare(source(CockpitKind::Metrics), bounds, &mut storage)?;
        assert_eq!(
            request.decode(200, Some("application/json"), body).err(),
            Some(Error::Limit)
        );
    }
    Ok(())
}

#[test]
fn log_stream_limits_precision_direction_and_metadata() -> Result<(), Error> {
    let request = Request::Logs(
        Via::Get,
        Logs::Range {
            query: "{job=\"api\"}",
            span: SPAN,
            step: 5,
            limit: 2,
            direction: Direction::Forward,
        },
    );
    let body = r#"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"job":"api"},"values":[["1700000000000000001","sensitive",{"source":"test"}],["1700000000000000002","entry"]]}]}}"#;
    let reply = json(request, body)?;
    assert!(!format!("{reply:?}").contains("sensitive"));
    let Data::Streams(streams) = reply.data else {
        unreachable!()
    };
    let line = streams
        .first()
        .and_then(|s| s.lines.first())
        .ok_or(Error::Response)?;
    assert_eq!(line.nanos, 1_700_000_000_000_000_001);
    assert_eq!(line.metadata.len(), 1);
    for invalid in [
        "1700000000000000000",
        "1700000060000000000",
        "18446744073709551616",
        "1.0",
    ] {
        assert!(json(request, &body.replace("1700000000000000002", invalid)).is_err());
    }
    let over = body.replace(r#""entry"]"#, r#""entry"],["1700000000000000003","extra"]"#);
    assert_eq!(json(request, &over).err(), Some(Error::Limit));
    Ok(())
}

#[test]
fn trace_identity_and_untrusted_result_projection() -> Result<(), Error> {
    let request = Request::Traces(Traces::ById {
        id: selection::TRACE,
        span: SPAN,
    });
    let (_, wire) = replies::reply(Action::TraceById);
    let encoded = "AQIDBAUGBwgJCgsMDQ4PEA==";
    let raw = wire.replace(encoded, selection::TRACE);
    assert!(matches!(json(request, &raw)?.data, Data::Spans(_)));
    for changed in [
        "AQIDBAUGBwgJCgsMDQ4PEQ==",
        "deadbeef",
        "0102030405060708090a0b0c0d0e0f11",
    ] {
        assert_eq!(
            json(request, &wire.replace(encoded, changed)).err(),
            Some(Error::Scope)
        );
    }
    assert!(json(request, &wire.replace("1700000000000000004", "1")).is_err());
    let tags = Request::Traces(Traces::Tags {
        scope: None,
        span: SPAN,
        limit: 1,
        v2: true,
    });
    assert_eq!(
        json(tags, r#"{"scopes":[{"name":"span","tags":["job","pod"]}]}"#).err(),
        Some(Error::Limit)
    );
    Ok(())
}
