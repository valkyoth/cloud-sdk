use super::Error;
use crate::endpoint::CockpitKind;
use cloud_sdk::Method;

/// Independent token grants from Cockpit regional v1. No grant implies
/// another, and a write-only ingestion token cannot authorize queries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Grant {
    /// read_only_metrics.
    ReadMetrics,
    /// read_only_logs.
    ReadLogs,
    /// read_only_traces.
    ReadTraces,
    /// full_access_metrics_rules.
    MetricsRules,
    /// full_access_logs_rules.
    LogsRules,
    /// full_access_alert_manager.
    AlertManager,
}

/// Explicit choice of method for the subset supporting both encodings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Via {
    /// Canonical origin-form query. URLs may appear in upstream logs.
    Get,
    /// Send parameters in the form body instead of the URL.
    Form,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Body {
    None,
    Form,
    Yaml,
    Json,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Reply {
    Metrics,
    Exemplars,
    Series,
    Names,
    Metadata,
    Build,
    Rules,
    Alerts,
    Logs,
    Exposition,
    RuleExport,
    Accepted,
    Queued,
    Echo,
    Trace,
    Search,
    Tags,
    TagScopes,
    TagValues,
    Status,
    Receivers,
    Silences,
    SilenceId,
    Silence,
    Notifications,
    NotificationGroups,
    ConfigExport,
}

/// Source-owned wire and permission metadata. Never accepts an arbitrary
/// suffix, method or path; a route template is diagnostic, not executable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Descriptor {
    /// Endpoint class, including the alert-manager/data-source distinction.
    pub kind: CockpitKind,
    /// Required token scope.
    pub grant: Grant,
    /// Exact HTTP method.
    pub method: Method,
    /// Reviewed HTTP route, with only named typed segments.
    pub template: &'static str,
    /// Neutral operation ID, also distinguishing GET and POST.
    pub operation: &'static str,
    /// Exact expected status.
    pub status: u16,
    pub(super) body: Body,
    pub(super) reply: Reply,
}

macro_rules! routes {
    ($($name:ident, $kind:ident, $grant:ident, $method:ident, $path:literal, $operation:literal, $body:ident, $reply:ident, $status:literal;)*) => {
        /// Closed, source-reviewed set of concrete Cockpit HTTP operations.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub enum Action {
            $(#[doc = concat!(stringify!($method), " ", $path)] $name,)*
        }
        impl Action {
            /// All supported method and route choices; wildcards are expanded.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// Exact admission and wire contract.
            #[must_use]
            pub const fn descriptor(self) -> Descriptor {
                match self { $(Self::$name => Descriptor {
                    kind: CockpitKind::$kind, grant: Grant::$grant,
                    method: Method::$method, template: $path, operation: $operation,
                    body: Body::$body, reply: Reply::$reply, status: $status,
                },)* }
            }
        }
    };
}

routes! {
    MetricInstant, Metrics, ReadMetrics, Get, "/prometheus/api/v1/query", "cockpit_metric_instant", None, Metrics, 200;
    MetricInstantForm, Metrics, ReadMetrics, Post, "/prometheus/api/v1/query", "cockpit_metric_instant_form", Form, Metrics, 200;
    MetricRange, Metrics, ReadMetrics, Get, "/prometheus/api/v1/query_range", "cockpit_metric_range", None, Metrics, 200;
    MetricRangeForm, Metrics, ReadMetrics, Post, "/prometheus/api/v1/query_range", "cockpit_metric_range_form", Form, Metrics, 200;
    MetricExemplars, Metrics, ReadMetrics, Get, "/prometheus/api/v1/query_exemplars", "cockpit_metric_exemplars", None, Exemplars, 200;
    MetricExemplarsForm, Metrics, ReadMetrics, Post, "/prometheus/api/v1/query_exemplars", "cockpit_metric_exemplars_form", Form, Exemplars, 200;
    MetricSeries, Metrics, ReadMetrics, Get, "/prometheus/api/v1/series", "cockpit_metric_series", None, Series, 200;
    MetricSeriesForm, Metrics, ReadMetrics, Post, "/prometheus/api/v1/series", "cockpit_metric_series_form", Form, Series, 200;
    MetricLabels, Metrics, ReadMetrics, Get, "/prometheus/api/v1/labels", "cockpit_metric_labels", None, Names, 200;
    MetricLabelsForm, Metrics, ReadMetrics, Post, "/prometheus/api/v1/labels", "cockpit_metric_labels_form", Form, Names, 200;
    MetricValues, Metrics, ReadMetrics, Get, "/prometheus/api/v1/label/{label}/values", "cockpit_metric_values", None, Names, 200;
    MetricMetadata, Metrics, ReadMetrics, Get, "/prometheus/api/v1/metadata", "cockpit_metric_metadata", None, Metadata, 200;
    MetricBuild, Metrics, ReadMetrics, Get, "/prometheus/api/v1/status/buildinfo", "cockpit_metric_build", None, Build, 200;
    MetricRules, Metrics, MetricsRules, Get, "/prometheus/api/v1/rules", "cockpit_metric_rules", None, Rules, 200;
    MetricAlerts, Metrics, MetricsRules, Get, "/prometheus/api/v1/alerts", "cockpit_metric_alerts", None, Alerts, 200;
    LogInstant, Logs, ReadLogs, Get, "/loki/api/v1/query", "cockpit_log_instant", None, Logs, 200;
    LogInstantForm, Logs, ReadLogs, Post, "/loki/api/v1/query", "cockpit_log_instant_form", Form, Logs, 200;
    LogRange, Logs, ReadLogs, Get, "/loki/api/v1/query_range", "cockpit_log_range", None, Logs, 200;
    LogRangeForm, Logs, ReadLogs, Post, "/loki/api/v1/query_range", "cockpit_log_range_form", Form, Logs, 200;
    LogSeries, Logs, ReadLogs, Get, "/loki/api/v1/series", "cockpit_log_series", None, Series, 200;
    LogSeriesForm, Logs, ReadLogs, Post, "/loki/api/v1/series", "cockpit_log_series_form", Form, Series, 200;
    LogLabels, Logs, ReadLogs, Get, "/loki/api/v1/labels", "cockpit_log_labels", None, Names, 200;
    LogLabelsForm, Logs, ReadLogs, Post, "/loki/api/v1/labels", "cockpit_log_labels_form", Form, Names, 200;
    LogLabel, Logs, ReadLogs, Get, "/loki/api/v1/label", "cockpit_log_label", None, Names, 200;
    LogLabelForm, Logs, ReadLogs, Post, "/loki/api/v1/label", "cockpit_log_label_form", Form, Names, 200;
    LogValues, Logs, ReadLogs, Get, "/loki/api/v1/label/{label}/values", "cockpit_log_values", None, Names, 200;
    LogValuesForm, Logs, ReadLogs, Post, "/loki/api/v1/label/{label}/values", "cockpit_log_values_form", Form, Names, 200;
    LogRules, Logs, LogsRules, Get, "/prometheus/api/v1/rules", "cockpit_log_rules", None, Rules, 200;
    LogAlerts, Logs, LogsRules, Get, "/prometheus/api/v1/alerts", "cockpit_log_alerts", None, Alerts, 200;
    Federate, Metrics, ReadMetrics, Get, "/federate", "cockpit_federate", None, Exposition, 200;
    MetricGroups, Metrics, MetricsRules, Get, "/prometheus/config/v1/rules", "cockpit_metric_groups", None, RuleExport, 200;
    MetricNamespace, Metrics, MetricsRules, Get, "/prometheus/config/v1/rules/{namespace}", "cockpit_metric_namespace", None, RuleExport, 200;
    MetricGroup, Metrics, MetricsRules, Get, "/prometheus/config/v1/rules/{namespace}/{group}", "cockpit_metric_group", None, RuleExport, 200;
    MetricSetGroup, Metrics, MetricsRules, Post, "/prometheus/config/v1/rules/{namespace}", "cockpit_metric_set_group", Yaml, Queued, 202;
    MetricDeleteGroup, Metrics, MetricsRules, Delete, "/prometheus/config/v1/rules/{namespace}/{group}", "cockpit_metric_delete_group", None, Queued, 202;
    MetricDeleteNamespace, Metrics, MetricsRules, Delete, "/prometheus/config/v1/rules/{namespace}", "cockpit_metric_delete_namespace", None, Queued, 202;
    LogGroups, Logs, LogsRules, Get, "/loki/api/v1/rules", "cockpit_log_groups", None, RuleExport, 200;
    LogNamespace, Logs, LogsRules, Get, "/loki/api/v1/rules/{namespace}", "cockpit_log_namespace", None, RuleExport, 200;
    LogGroup, Logs, LogsRules, Get, "/loki/api/v1/rules/{namespace}/{group}", "cockpit_log_group", None, RuleExport, 200;
    LogSetGroup, Logs, LogsRules, Post, "/loki/api/v1/rules/{namespace}", "cockpit_log_set_group", Yaml, Queued, 202;
    LogDeleteGroup, Logs, LogsRules, Delete, "/loki/api/v1/rules/{namespace}/{group}", "cockpit_log_delete_group", None, Queued, 202;
    LogDeleteNamespace, Logs, LogsRules, Delete, "/loki/api/v1/rules/{namespace}", "cockpit_log_delete_namespace", None, Queued, 202;
    LegacyGroups, Logs, LogsRules, Get, "/api/prom/rules", "cockpit_legacy_groups", None, RuleExport, 200;
    LegacyNamespace, Logs, LogsRules, Get, "/api/prom/rules/{namespace}", "cockpit_legacy_namespace", None, RuleExport, 200;
    LegacyGroup, Logs, LogsRules, Get, "/api/prom/rules/{namespace}/{group}", "cockpit_legacy_group", None, RuleExport, 200;
    LegacySetGroup, Logs, LogsRules, Post, "/api/prom/rules/{namespace}", "cockpit_legacy_set_group", Yaml, Queued, 202;
    LegacyDeleteGroup, Logs, LogsRules, Delete, "/api/prom/rules/{namespace}/{group}", "cockpit_legacy_delete_group", None, Queued, 202;
    LegacyDeleteNamespace, Logs, LogsRules, Delete, "/api/prom/rules/{namespace}", "cockpit_legacy_delete_namespace", None, Queued, 202;
    TraceEcho, Traces, ReadTraces, Get, "/api/echo", "cockpit_trace_echo", None, Echo, 200;
    TraceById, Traces, ReadTraces, Get, "/api/traces/{trace}", "cockpit_trace_by_id", None, Trace, 200;
    TraceSearch, Traces, ReadTraces, Get, "/api/search", "cockpit_trace_search", None, Search, 200;
    TraceTags, Traces, ReadTraces, Get, "/api/search/tags", "cockpit_trace_tags", None, Tags, 200;
    TraceTagsV2, Traces, ReadTraces, Get, "/api/v2/search/tags", "cockpit_trace_tags_v2", None, TagScopes, 200;
    TraceValues, Traces, ReadTraces, Get, "/api/search/tag/{tag}/values", "cockpit_trace_values", None, Tags, 200;
    TraceValuesV2, Traces, ReadTraces, Get, "/api/v2/search/tag/{tag}/values", "cockpit_trace_values_v2", None, TagValues, 200;
    ManagerBuild, AlertManager, AlertManager, Get, "/alertmanager/api/v1/status/buildinfo", "cockpit_manager_build", None, Build, 200;
    ManagerStatus, AlertManager, AlertManager, Get, "/alertmanager/api/v2/status", "cockpit_manager_status", None, Status, 200;
    ManagerReceivers, AlertManager, AlertManager, Get, "/alertmanager/api/v2/receivers", "cockpit_manager_receivers", None, Receivers, 200;
    ManagerSilences, AlertManager, AlertManager, Get, "/alertmanager/api/v2/silences", "cockpit_manager_silences", None, Silences, 200;
    ManagerSetSilence, AlertManager, AlertManager, Post, "/alertmanager/api/v2/silences", "cockpit_manager_set_silence", Json, SilenceId, 200;
    ManagerSilence, AlertManager, AlertManager, Get, "/alertmanager/api/v2/silence/{id}", "cockpit_manager_silence", None, Silence, 200;
    ManagerExpireSilence, AlertManager, AlertManager, Delete, "/alertmanager/api/v2/silence/{id}", "cockpit_manager_expire_silence", None, Accepted, 200;
    ManagerAlerts, AlertManager, AlertManager, Get, "/alertmanager/api/v2/alerts", "cockpit_manager_alerts", None, Notifications, 200;
    ManagerSend, AlertManager, AlertManager, Post, "/alertmanager/api/v2/alerts", "cockpit_manager_send", Json, Accepted, 200;
    ManagerGroups, AlertManager, AlertManager, Get, "/alertmanager/api/v2/alerts/groups", "cockpit_manager_groups", None, NotificationGroups, 200;
    ManagerConfig, AlertManager, AlertManager, Get, "/api/v1/alerts", "cockpit_manager_config", None, ConfigExport, 200;
    ManagerSetConfig, AlertManager, AlertManager, Post, "/api/v1/alerts", "cockpit_manager_set_config", Yaml, Accepted, 201;
    ManagerDeleteConfig, AlertManager, AlertManager, Delete, "/api/v1/alerts", "cockpit_manager_delete_config", None, Accepted, 200;
}

impl Action {
    pub(super) fn via(self, via: Via) -> Result<Self, Error> {
        if via == Via::Get {
            return Ok(self);
        }
        match self {
            Self::MetricInstant => Ok(Self::MetricInstantForm),
            Self::MetricRange => Ok(Self::MetricRangeForm),
            Self::MetricExemplars => Ok(Self::MetricExemplarsForm),
            Self::MetricSeries => Ok(Self::MetricSeriesForm),
            Self::MetricLabels => Ok(Self::MetricLabelsForm),
            Self::LogInstant => Ok(Self::LogInstantForm),
            Self::LogRange => Ok(Self::LogRangeForm),
            Self::LogSeries => Ok(Self::LogSeriesForm),
            Self::LogLabels => Ok(Self::LogLabelsForm),
            Self::LogLabel => Ok(Self::LogLabelForm),
            Self::LogValues => Ok(Self::LogValuesForm),
            _ => Err(Error::Unsupported),
        }
    }
}
