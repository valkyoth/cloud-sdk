use crate::endpoint::CockpitKind;
use cloud_sdk::{operation::OperationId, operation_id};

/// A writable Cockpit data-source class. No alert-manager audience.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Signal {
    /// Mimir.
    Metrics,
    /// Loki.
    Logs,
    /// Tempo.
    Traces,
}

impl Signal {
    /// The corresponding C6 audience.
    #[must_use]
    pub const fn kind(self) -> CockpitKind {
        match self {
            Self::Metrics => CockpitKind::Metrics,
            Self::Logs => CockpitKind::Logs,
            Self::Traces => CockpitKind::Traces,
        }
    }
}

/// A schema representation before compression.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    /// UTF-8 JSON.
    Json,
    /// Binary, unframed protobuf (not a gRPC message).
    Protobuf,
}

/// Optional HTTP request coding, always applied by this SDK after validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Compression {
    /// No compression and no Content-Encoding field.
    Identity,
    /// One gzip member.
    Gzip,
}

/// Exactly the HTTP write paths in the reviewed Cockpit inventory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    /// Mimir Prometheus Remote Write v1.
    RemoteWrite,
    /// Loki PushRequest.
    LokiPush,
    /// OTLP/HTTP Export, routed according to signal.
    Otlp(Signal),
    /// Jaeger Thrift over HTTP.
    Jaeger,
    /// Zipkin v2 HTTP.
    Zipkin,
}

impl Operation {
    /// No operation can override its data-source class.
    #[must_use]
    pub const fn signal(self) -> Signal {
        match self {
            Self::RemoteWrite => Signal::Metrics,
            Self::LokiPush => Signal::Logs,
            Self::Otlp(signal) => signal,
            Self::Jaeger | Self::Zipkin => Signal::Traces,
        }
    }

    /// Literal POST target. There are no suffixes, query parameters or RPC paths.
    #[must_use]
    pub const fn path(self) -> &'static str {
        match self {
            Self::RemoteWrite => "/api/v1/push",
            Self::LokiPush => "/loki/api/v1/push",
            Self::Otlp(Signal::Metrics) => "/otlp/v1/metrics",
            Self::Otlp(Signal::Logs) => "/otlp/v1/logs",
            Self::Otlp(Signal::Traces) => "/otlp/v1/traces",
            Self::Jaeger => "/jaeger",
            Self::Zipkin => "/zipkin",
        }
    }

    /// Stable neutral SDK operation identifier.
    #[must_use]
    pub const fn id(self) -> OperationId {
        match self {
            Self::RemoteWrite => operation_id!("cockpit_remote_write"),
            Self::LokiPush => operation_id!("cockpit_loki_push"),
            Self::Otlp(Signal::Metrics) => operation_id!("cockpit_export_metrics"),
            Self::Otlp(Signal::Logs) => operation_id!("cockpit_export_logs"),
            Self::Otlp(Signal::Traces) => operation_id!("cockpit_export_traces"),
            Self::Jaeger => operation_id!("cockpit_jaeger"),
            Self::Zipkin => operation_id!("cockpit_zipkin"),
        }
    }
}

/// HTTP request profiles. Input to [`super::Batch::from_uncompressed`]
/// never has a compression header, length prefix, transport or RPC envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// Prometheus v1 WriteRequest. Always Snappy block encoded.
    RemoteWrite,
    /// Loki PushRequest. Always Snappy block encoded.
    LokiProtobuf,
    /// Loki streams JSON with string nanoseconds.
    LokiJson(Compression),
    /// OTLP/HTTP Export request for the given signal.
    Otlp(Signal, Encoding, Compression),
    /// Single binary Thrift Batch, no service call wrapper.
    Jaeger,
    /// Zipkin v2 array or protobuf ListOfSpans.
    Zipkin(Encoding, Compression),
}

impl Format {
    /// The only operation accepting this format.
    #[must_use]
    pub const fn operation(self) -> Operation {
        match self {
            Self::RemoteWrite => Operation::RemoteWrite,
            Self::LokiJson(_) | Self::LokiProtobuf => Operation::LokiPush,
            Self::Otlp(signal, ..) => Operation::Otlp(signal),
            Self::Jaeger => Operation::Jaeger,
            Self::Zipkin(..) => Operation::Zipkin,
        }
    }

    /// Exact Content-Type, without user-controlled parameters.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::LokiJson(_)
            | Self::Otlp(_, Encoding::Json, _)
            | Self::Zipkin(Encoding::Json, _) => "application/json",
            Self::Jaeger => "application/vnd.apache.thrift.binary",
            _ => "application/x-protobuf",
        }
    }

    /// HTTP Content-Encoding. Loki Snappy is intrinsic to its protobuf
    /// profile, not a second HTTP coding.
    #[must_use]
    pub const fn content_encoding(self) -> Option<&'static str> {
        match self {
            Self::RemoteWrite => Some("snappy"),
            Self::LokiJson(Compression::Gzip)
            | Self::Otlp(_, _, Compression::Gzip)
            | Self::Zipkin(_, Compression::Gzip) => Some("gzip"),
            _ => None,
        }
    }
}
