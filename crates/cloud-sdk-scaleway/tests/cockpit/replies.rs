use super::Action;

pub fn reply(action: Action) -> (&'static str, &'static str) {
    const JSON: &str = "application/json; charset=utf-8";
    match action {
        Action::MetricInstant
        | Action::MetricInstantForm
        | Action::LogInstant
        | Action::LogInstantForm => (
            JSON,
            r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"job":"api"},"value":[1700000000,"14"]}]}}"#,
        ),
        Action::MetricRange | Action::MetricRangeForm => (
            JSON,
            r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"job":"api"},"values":[[1700000000,"1"],[1700000015,"+Inf"]]}]}}"#,
        ),
        Action::MetricExemplars | Action::MetricExemplarsForm => (
            JSON,
            r#"{"status":"success","data":[{"seriesLabels":{"job":"api"},"exemplars":[{"labels":{"job":"api"},"value":"1.2","timestamp":1700000000}]}]}"#,
        ),
        Action::MetricSeries
        | Action::MetricSeriesForm
        | Action::LogSeries
        | Action::LogSeriesForm => (JSON, r#"{"status":"success","data":[{"job":"api"}]}"#),
        Action::MetricLabels
        | Action::MetricLabelsForm
        | Action::MetricValues
        | Action::LogLabels
        | Action::LogLabelsForm
        | Action::LogLabel
        | Action::LogLabelForm
        | Action::LogValues
        | Action::LogValuesForm => (JSON, r#"{"status":"success","data":["job"]}"#),
        Action::MetricMetadata => (
            JSON,
            r#"{"status":"success","data":{"up":[{"type":"gauge","help":"Ready","unit":""}]}}"#,
        ),
        Action::MetricBuild | Action::ManagerBuild => {
            (JSON, r#"{"status":"success","data":{"version":"2.16.0"}}"#)
        }
        Action::MetricRules | Action::LogRules => (
            JSON,
            r#"{"status":"success","data":{"groups":[{"file":"ops","name":"latency","rules":[{"query":"up","name":"latency","type":"recording","health":"ok"}]}]}}"#,
        ),
        Action::MetricAlerts | Action::LogAlerts => (
            JSON,
            r#"{"status":"success","data":{"alerts":[{"labels":{"alertname":"latency"},"annotations":{"summary":"High"},"state":"pending","value":"1"}]}}"#,
        ),
        Action::LogRange | Action::LogRangeForm => (
            JSON,
            r#"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"job":"api"},"values":[["1700000000000000001","entry"]]}]}}"#,
        ),
        Action::Federate => (
            "text/plain; version=0.0.4; charset=utf-8",
            "# TYPE up gauge\nup{job=\"api\"} 1 1700000000000\n",
        ),
        Action::MetricGroups
        | Action::MetricNamespace
        | Action::LogGroups
        | Action::LogNamespace
        | Action::LegacyGroups
        | Action::LegacyNamespace => ("application/yaml", "ops:\n- name: latency\n  rules: []\n"),
        Action::MetricGroup | Action::LogGroup | Action::LegacyGroup => (
            "application/yaml",
            "name: latency\ninterval: 60s\nrules: []\n",
        ),
        Action::MetricSetGroup
        | Action::MetricDeleteGroup
        | Action::MetricDeleteNamespace
        | Action::LogSetGroup
        | Action::LogDeleteGroup
        | Action::LogDeleteNamespace
        | Action::LegacySetGroup
        | Action::LegacyDeleteGroup
        | Action::LegacyDeleteNamespace => (
            JSON,
            r#"{"status":"success","data":null,"errorType":"","error":""}"#,
        ),
        Action::ManagerExpireSilence
        | Action::ManagerSend
        | Action::ManagerSetConfig
        | Action::ManagerDeleteConfig => ("", ""),
        Action::TraceEcho => ("text/plain", "echo"),
        Action::TraceById => (
            JSON,
            r#"{"batches":[{"scopeSpans":[{"spans":[{"name":"query","traceId":"AQIDBAUGBwgJCgsMDQ4PEA==","spanId":"AQIDBAUGBwg=","startTimeUnixNano":"1700000000000000003","endTimeUnixNano":"1700000000000000004"}]}]}]}"#,
        ),
        Action::TraceSearch => (
            JSON,
            r#"{"traces":[{"traceID":"0102030405060708090a0b0c0d0e0f10","rootServiceName":"api","startTimeUnixNano":"1700000000000000001","durationMs":37}]}"#,
        ),
        Action::TraceTags => (JSON, r#"{"tagNames":["service.name"]}"#),
        Action::TraceTagsV2 => (
            JSON,
            r#"{"scopes":[{"name":"span","tags":["service.name"]}]}"#,
        ),
        Action::TraceValues => (JSON, r#"{"tagValues":["api"]}"#),
        Action::TraceValuesV2 => (JSON, r#"{"tagValues":[{"type":"string","value":"api"}]}"#),
        Action::ManagerStatus => (
            JSON,
            r#"{"uptime":"2023-11-14T22:13:20Z","cluster":{"status":"ready"},"versionInfo":{"version":"1","revision":"a","branch":"main","buildUser":"ci","buildDate":"2023-11-14T22:13:20Z","goVersion":"go"},"config":{"original":"secret"}}"#,
        ),
        Action::ManagerReceivers => (JSON, r#"[{"name":"ops"}]"#),
        Action::ManagerSilences => (
            JSON,
            r#"[{"id":"33333333-2222-4333-8444-555555555555","matchers":[{"name":"job","value":"api","isRegex":false}],"status":{"state":"active"},"startsAt":"2023-11-14T22:13:20Z","endsAt":"2023-11-14T23:13:20Z","updatedAt":"2023-11-14T22:13:20Z","createdBy":"operator","comment":"maintenance"}]"#,
        ),
        Action::ManagerSetSilence => (
            JSON,
            r#"{"silenceID":"33333333-2222-4333-8444-555555555555"}"#,
        ),
        Action::ManagerSilence => (
            JSON,
            r#"{"id":"33333333-2222-4333-8444-555555555555","matchers":[{"name":"job","value":"api","isRegex":false}],"status":{"state":"active"},"startsAt":"2023-11-14T22:13:20Z","endsAt":"2023-11-14T23:13:20Z","updatedAt":"2023-11-14T22:13:20Z","createdBy":"operator","comment":"maintenance"}"#,
        ),
        Action::ManagerAlerts => (
            JSON,
            r#"[{"fingerprint":"ab12","labels":{"alertname":"latency"},"annotations":{"summary":"High"},"receivers":[{"name":"ops"}],"status":{"state":"active","inhibitedBy":[],"silencedBy":[],"mutedBy":[]},"startsAt":"2023-11-14T22:13:20Z","endsAt":"2023-11-14T23:13:20Z","updatedAt":"2023-11-14T22:13:20Z"}]"#,
        ),
        Action::ManagerGroups => (
            JSON,
            r#"[{"labels":{"alertname":"latency"},"receiver":{"name":"ops"},"alerts":[{"fingerprint":"ab12","labels":{"alertname":"latency"},"annotations":{"summary":"High"},"receivers":[{"name":"ops"}],"status":{"state":"active","inhibitedBy":[],"silencedBy":[],"mutedBy":[]},"startsAt":"2023-11-14T22:13:20Z","endsAt":"2023-11-14T23:13:20Z","updatedAt":"2023-11-14T22:13:20Z"}]}]"#,
        ),
        Action::ManagerConfig => (
            "application/yaml",
            "alertmanager_config: |\n  route:\n    receiver: ops\n",
        ),
        _ => unreachable!(),
    }
}
