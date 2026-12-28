use super::*;
use cloud_sdk_scaleway::wire::scalar::Timestamp;

pub const TRACE: &str = "0102030405060708090a0b0c0d0e0f10";
const RULES: [Rule<'static>; 1] = [Rule {
    name: "latency",
    class: Class::Record,
    expression: "up",
    labels: &[],
    annotations: &[],
}];

pub fn test_silence() -> Silence<'static> {
    Silence {
        id: None,
        matchers: &[Matcher {
            name: "job",
            value: "api",
            regex: false,
            equal: true,
        }],
        starts: ok(Timestamp::new(1_700_000_000, 0)),
        ends: ok(Timestamp::new(1_700_000_060, 0)),
        author: "operator",
        comment: "maintenance",
    }
}

pub fn config() -> AlertConfig<'static> {
    AlertConfig {
        receiver: "ops",
        webhook_host: "receiver.example.com",
        webhook_path: "alerts",
    }
}

pub fn notifications() -> [Alert<'static>; 1] {
    [Alert {
        labels: &[Label {
            name: "alertname",
            value: "Unavailable",
        }],
        annotations: &[],
        starts: test_silence().starts,
        ends: test_silence().ends,
    }]
}

pub fn request<'a>(action: Action, alerts: &'a [Alert<'a>]) -> Request<'a> {
    match action {
        Action::MetricInstant => Request::Metrics(
            Via::Get,
            Metrics::Instant {
                query: "up",
                time: SPAN.start,
            },
        ),
        Action::MetricInstantForm => Request::Metrics(
            Via::Form,
            Metrics::Instant {
                query: "up",
                time: SPAN.start,
            },
        ),
        Action::MetricRange => Request::Metrics(
            Via::Get,
            Metrics::Range {
                query: "up",
                span: SPAN,
                step: 15,
            },
        ),
        Action::MetricRangeForm => Request::Metrics(
            Via::Form,
            Metrics::Range {
                query: "up",
                span: SPAN,
                step: 15,
            },
        ),
        Action::MetricExemplars => Request::Metrics(
            Via::Get,
            Metrics::Exemplars {
                query: "up",
                span: SPAN,
            },
        ),
        Action::MetricExemplarsForm => Request::Metrics(
            Via::Form,
            Metrics::Exemplars {
                query: "up",
                span: SPAN,
            },
        ),
        Action::MetricSeries => Request::Metrics(
            Via::Get,
            Metrics::Series {
                selectors: &["{job=\"api\"}"],
                span: SPAN,
            },
        ),
        Action::MetricSeriesForm => Request::Metrics(
            Via::Form,
            Metrics::Series {
                selectors: &["{job=\"api\"}"],
                span: SPAN,
            },
        ),
        Action::MetricLabels => Request::Metrics(
            Via::Get,
            Metrics::Labels {
                selectors: &[],
                span: SPAN,
            },
        ),
        Action::MetricLabelsForm => Request::Metrics(
            Via::Form,
            Metrics::Labels {
                selectors: &[],
                span: SPAN,
            },
        ),
        Action::MetricValues => Request::Metrics(
            Via::Get,
            Metrics::Values {
                label: "job",
                selectors: &[],
                span: SPAN,
            },
        ),
        Action::MetricMetadata => Request::Metrics(
            Via::Get,
            Metrics::Metadata {
                metric: Some("up"),
                limit: 10,
            },
        ),
        Action::MetricBuild => Request::Metrics(Via::Get, Metrics::Build),
        Action::MetricRules => Request::Rules(Ruler::Metrics, Rules::Active),
        Action::MetricAlerts => Request::Rules(Ruler::Metrics, Rules::Alerts),
        Action::LogInstant => Request::Logs(
            Via::Get,
            Logs::Instant {
                query: "sum(rate({job=\"api\"}[2m]))",
                time: SPAN.start,
            },
        ),
        Action::LogInstantForm => Request::Logs(
            Via::Form,
            Logs::Instant {
                query: "sum(rate({job=\"api\"}[2m]))",
                time: SPAN.start,
            },
        ),
        Action::LogRange => Request::Logs(
            Via::Get,
            Logs::Range {
                query: "{job=\"api\"}",
                span: SPAN,
                step: 15,
                limit: 10,
                direction: Direction::Forward,
            },
        ),
        Action::LogRangeForm => Request::Logs(
            Via::Form,
            Logs::Range {
                query: "{job=\"api\"}",
                span: SPAN,
                step: 15,
                limit: 10,
                direction: Direction::Forward,
            },
        ),
        Action::LogSeries => Request::Logs(
            Via::Get,
            Logs::Series {
                selectors: &["{job=\"api\"}"],
                span: SPAN,
            },
        ),
        Action::LogSeriesForm => Request::Logs(
            Via::Form,
            Logs::Series {
                selectors: &["{job=\"api\"}"],
                span: SPAN,
            },
        ),
        Action::LogLabels => Request::Logs(
            Via::Get,
            Logs::Labels {
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogLabelsForm => Request::Logs(
            Via::Form,
            Logs::Labels {
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogLabel => Request::Logs(
            Via::Get,
            Logs::Label {
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogLabelForm => Request::Logs(
            Via::Form,
            Logs::Label {
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogValues => Request::Logs(
            Via::Get,
            Logs::Values {
                label: "job",
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogValuesForm => Request::Logs(
            Via::Form,
            Logs::Values {
                label: "job",
                selector: None,
                span: SPAN,
            },
        ),
        Action::LogRules => Request::Rules(Ruler::Logs, Rules::Active),
        Action::LogAlerts => Request::Rules(Ruler::Logs, Rules::Alerts),
        Action::Federate => Request::Metrics(Via::Get, Metrics::Federate(&["up"])),
        Action::MetricGroups => Request::Rules(Ruler::Metrics, Rules::Groups),
        Action::MetricNamespace => Request::Rules(Ruler::Metrics, Rules::Namespace("ops")),
        Action::MetricGroup => Request::Rules(
            Ruler::Metrics,
            Rules::Group {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::MetricSetGroup => Request::Rules(
            Ruler::Metrics,
            Rules::SetGroup {
                namespace: "ops",
                group: RuleGroup {
                    name: "latency",
                    interval_seconds: 60,
                    rules: &RULES,
                },
            },
        ),
        Action::MetricDeleteGroup => Request::Rules(
            Ruler::Metrics,
            Rules::DeleteGroup {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::MetricDeleteNamespace => {
            Request::Rules(Ruler::Metrics, Rules::DeleteNamespace("ops"))
        }
        Action::LogGroups => Request::Rules(Ruler::Logs, Rules::Groups),
        Action::LogNamespace => Request::Rules(Ruler::Logs, Rules::Namespace("ops")),
        Action::LogGroup => Request::Rules(
            Ruler::Logs,
            Rules::Group {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::LogSetGroup => Request::Rules(
            Ruler::Logs,
            Rules::SetGroup {
                namespace: "ops",
                group: RuleGroup {
                    name: "latency",
                    interval_seconds: 60,
                    rules: &RULES,
                },
            },
        ),
        Action::LogDeleteGroup => Request::Rules(
            Ruler::Logs,
            Rules::DeleteGroup {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::LogDeleteNamespace => Request::Rules(Ruler::Logs, Rules::DeleteNamespace("ops")),
        Action::LegacyGroups => Request::Rules(Ruler::LegacyLogs, Rules::Groups),
        Action::LegacyNamespace => Request::Rules(Ruler::LegacyLogs, Rules::Namespace("ops")),
        Action::LegacyGroup => Request::Rules(
            Ruler::LegacyLogs,
            Rules::Group {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::LegacySetGroup => Request::Rules(
            Ruler::LegacyLogs,
            Rules::SetGroup {
                namespace: "ops",
                group: RuleGroup {
                    name: "latency",
                    interval_seconds: 60,
                    rules: &RULES,
                },
            },
        ),
        Action::LegacyDeleteGroup => Request::Rules(
            Ruler::LegacyLogs,
            Rules::DeleteGroup {
                namespace: "ops",
                group: "latency",
            },
        ),
        Action::LegacyDeleteNamespace => {
            Request::Rules(Ruler::LegacyLogs, Rules::DeleteNamespace("ops"))
        }
        Action::TraceEcho => Request::Traces(Traces::Echo),
        Action::TraceById => Request::Traces(Traces::ById {
            id: TRACE,
            span: SPAN,
        }),
        Action::TraceSearch => Request::Traces(Traces::Search {
            query: "{duration > 1s}",
            span: SPAN,
            limit: 5,
        }),
        Action::TraceTags => Request::Traces(Traces::Tags {
            scope: Some(TagScope::Span),
            span: SPAN,
            limit: 10,
            v2: false,
        }),
        Action::TraceTagsV2 => Request::Traces(Traces::Tags {
            scope: Some(TagScope::Span),
            span: SPAN,
            limit: 10,
            v2: true,
        }),
        Action::TraceValues => Request::Traces(Traces::Values {
            tag: "service.name",
            span: SPAN,
            limit: 10,
            v2: false,
        }),
        Action::TraceValuesV2 => Request::Traces(Traces::Values {
            tag: "service.name",
            span: SPAN,
            limit: 10,
            v2: true,
        }),
        Action::ManagerBuild => Request::Manager(Manager::Build),
        Action::ManagerStatus => Request::Manager(Manager::Status),
        Action::ManagerReceivers => Request::Manager(Manager::Receivers),
        Action::ManagerSilences => Request::Manager(Manager::Silences),
        Action::ManagerSetSilence => Request::Manager(Manager::SetSilence(test_silence())),
        Action::ManagerSilence => Request::Manager(Manager::Silence(ok(ResourceId::new(SILENCE)))),
        Action::ManagerExpireSilence => {
            Request::Manager(Manager::ExpireSilence(ok(ResourceId::new(SILENCE))))
        }
        Action::ManagerAlerts => Request::Manager(Manager::Alerts),
        Action::ManagerSend => Request::Manager(Manager::Send(alerts)),
        Action::ManagerGroups => Request::Manager(Manager::Groups),
        Action::ManagerConfig => Request::Manager(Manager::Config),
        Action::ManagerSetConfig => Request::Manager(Manager::SetConfig(config())),
        Action::ManagerDeleteConfig => Request::Manager(Manager::DeleteConfig),
        _ => unreachable!(),
    }
}
