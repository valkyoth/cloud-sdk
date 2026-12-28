use super::*;

fn rule(expression: &str) -> Rule<'_> {
    Rule {
        name: "Latency",
        expression,
        class: Class::Alert { for_seconds: 90 },
        labels: &[Label {
            name: "job",
            value: "api",
        }],
        annotations: &[Label {
            name: "summary",
            value: "a \"quoted\" event\n",
        }],
    }
}

fn set<'a>(rules: &'a [Rule<'a>], namespace: &'a str, interval_seconds: u32) -> Request<'a> {
    Request::Rules(
        Ruler::Metrics,
        Rules::SetGroup {
            namespace,
            group: RuleGroup {
                name: "latency",
                interval_seconds,
                rules,
            },
        },
    )
}

#[test]
fn conditional_rule_replacement_and_yaml_flow_mapping() -> Result<(), Error> {
    let mut storage = [0; 4096];
    let rules = [rule("rate(up[1h]) > 2")];
    let dest = source(CockpitKind::Metrics);
    let empty = set(&rules, "ops", 15).prepare(dest, bounds(), &mut storage)?;
    assert!(empty.decode(202, Some("application/json"), &[]).is_err());
    {
        let p = set(&rules, "ops", 15).prepare(dest, bounds(), &mut storage)?;
        assert_eq!(p.action().risk(), Risk::BillableDestructive);
        assert_eq!(p.target(), "/prometheus/config/v1/rules/ops");
        assert_eq!(p.content_type(), Some("application/yaml"));
        let doc: serde_json::Value = ok(serde_json::from_slice(p.body()));
        assert_eq!(
            doc.pointer("/rules/0/annotations/summary")
                .and_then(serde_json::Value::as_str),
            Some("a \"quoted\" event\n")
        );
        assert_eq!(
            doc.pointer("/interval").and_then(serde_json::Value::as_str),
            Some("15s")
        );
        assert_eq!(p.decode(200, None, &[]).err(), Some(Error::Status(200)));
    }
    for ns in ["..", "ns%2Fgroup", "a/b", "a?name=b", ""] {
        assert!(
            set(&rules, ns, 60)
                .prepare(dest, bounds(), &mut storage)
                .is_err()
        );
    }
    for bad in [
        "up[61m]",
        "up[2h]",
        "up[3601s]",
        "up[1d]",
        "up[1h:10s]",
        "up @ 42",
        "up offset 2d",
    ] {
        assert!(
            set(&[rule(bad)], "ops", 60)
                .prepare(dest, bounds(), &mut storage)
                .is_err()
        );
    }
    assert!(matches!(
        set(&rules, "ops", 14).prepare(dest, bounds(), &mut storage),
        Err(Error::Limit)
    ));
    assert!(matches!(
        set(&[rule("up"); 21], "ops", 15).prepare(dest, bounds(), &mut storage),
        Err(Error::Limit)
    ));
    let fields = [
        Label {
            name: "job",
            value: "one",
        },
        Label {
            name: "job",
            value: "two",
        },
    ];
    let duplicate = Rule {
        labels: &fields,
        ..rule("up")
    };
    assert!(matches!(
        set(&[duplicate], "ops", 60).prepare(dest, bounds(), &mut storage),
        Err(Error::Invalid)
    ));
    Ok(())
}

#[test]
fn bound_receiver_and_inert_configuration_export() -> Result<(), Error> {
    let source = source(CockpitKind::AlertManager);
    let mut storage = [0; 4096];
    let submit = |config| Request::Manager(Manager::SetConfig(config));
    {
        let p = submit(selection::config()).prepare(source, bounds(), &mut storage)?;
        let doc: serde_json::Value = ok(serde_json::from_slice(p.body()));
        let nested = doc
            .get("alertmanager_config")
            .and_then(serde_json::Value::as_str)
            .ok_or(Error::Response)?;
        assert!(nested.contains("url: 'https://receiver.example.com/alerts'"));
        assert_eq!(p.action().risk(), Risk::BillableDestructive);
        assert!(matches!(p.decode(201, None, &[])?.data, Data::Accepted));
    }
    for host in [
        "127.0.0.1",
        "localhost",
        "name.local",
        "a..example",
        "https://valid.example",
        "foo@example.org",
        "valid.example/",
        "x.example:443",
        "a.example#secret",
    ] {
        let config = AlertConfig {
            webhook_host: host,
            ..selection::config()
        };
        assert!(
            submit(config)
                .prepare(source, bounds(), &mut storage)
                .is_err()
        );
    }
    let export = Request::Manager(Manager::Config).prepare(source, bounds(), &mut storage)?;
    let wire = b"alertmanager_config: |\n  route:\n    receiver: 'sensitive'\n";
    let response = export.decode(200, Some("application/yaml"), wire)?;
    assert!(!format!("{response:?}").contains("sensitive"));
    let Data::ManagerExport(doc) = response.data else {
        unreachable!()
    };
    assert!(doc.with_export(|s| s.as_bytes() == wire));
    let group = Request::Rules(
        Ruler::Logs,
        Rules::Group {
            namespace: "ops",
            group: "latency",
        },
    );
    assert_eq!(
        prepared(group, &mut storage)
            .decode(200, Some("text/yaml"), b"name: wrong\nrules: []\n")
            .err(),
        Some(Error::Response)
    );
    Ok(())
}

#[test]
fn silences_require_a_positive_match_and_correlate_replacement() -> Result<(), Error> {
    let source = source(CockpitKind::AlertManager);
    let mut storage = [0; 4096];
    let set = |s| Request::Manager(Manager::SetSilence(s));
    let broad = [Matcher {
        name: "job",
        value: ".*",
        regex: true,
        equal: true,
    }];
    let invalid = Silence {
        matchers: &broad,
        ..selection::test_silence()
    };
    assert!(matches!(
        set(invalid).prepare(source, bounds(), &mut storage),
        Err(Error::Invalid)
    ));
    let invalid = Silence {
        ends: selection::test_silence().starts,
        ..selection::test_silence()
    };
    assert!(matches!(
        set(invalid).prepare(source, bounds(), &mut storage),
        Err(Error::Invalid)
    ));
    let replace = Silence {
        id: Some(ok(ResourceId::new(SILENCE))),
        ..selection::test_silence()
    };
    let p = set(replace).prepare(source, bounds(), &mut storage)?;
    assert_eq!(p.action().risk(), Risk::BillableDestructive);
    let body: serde_json::Value = ok(serde_json::from_slice(p.body()));
    assert_eq!(
        body.get("id").and_then(serde_json::Value::as_str),
        Some(SILENCE)
    );
    let wrong = format!(r#"{{"silenceID":"{PROJECT}"}}"#);
    assert_eq!(
        p.decode(200, Some("application/json"), wrong.as_bytes())
            .err(),
        Some(Error::Response)
    );
    Ok(())
}

#[test]
fn federation_preserves_escaped_labels_and_rejects_ambiguous_values() -> Result<(), Error> {
    let request = Request::Metrics(Via::Get, Metrics::Federate(&["up"]));
    let decode = |body: &str| {
        prepared(request, &mut [0; 512]).decode(
            200,
            Some("text/plain; version=0.0.4"),
            body.as_bytes(),
        )
    };
    let reply = decode(r#"up{job="a\"b\nc"} 1.5 1700000000000"#)?;
    let Data::Federation(samples) = reply.data else {
        unreachable!()
    };
    let first = samples.first().ok_or(Error::Response)?;
    assert_eq!(first.timestamp_ms, Some(1_700_000_000_000));
    assert!(
        first
            .labels
            .first()
            .is_some_and(|(_, v)| v.with_text(|s| s == "a\"b\nc"))
    );
    for bad in [
        r#"up{job="a",job="b"} 1"#,
        r#"up{job="\x"} 1"#,
        "up not-a-number",
        "up 12 -1 extra",
        "<html>bad</html>",
    ] {
        assert!(decode(bad).is_err());
    }
    Ok(())
}
