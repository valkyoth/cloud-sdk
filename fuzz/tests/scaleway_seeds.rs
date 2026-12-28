//! Each fixture has a reviewed outcome, including inputs which exercise a
//! secondary branch (e.g. XML escaping) but are not accepted as a document.
#![forbid(unsafe_code)]

#[path = "../support/scaleway/binary.rs"]
mod binary;
#[path = "../support/scaleway/source.rs"]
mod fixture;
#[path = "../support/scaleway/replay.rs"]
mod replay;

#[path = "scaleway/data_plane.rs"]
mod data_plane;
#[path = "scaleway/limits.rs"]
mod limits;

#[path = "../support/scaleway/cockpit.rs"]
mod cockpit;
#[path = "../support/scaleway/control.rs"]
mod control;
#[path = "../support/scaleway/forms.rs"]
mod forms;
#[path = "../support/scaleway/generative.rs"]
mod generative;
#[path = "../support/scaleway/ingestion.rs"]
mod ingestion;
#[path = "../support/scaleway/json.rs"]
mod json;
#[path = "../support/scaleway/messages.rs"]
mod messages;
#[path = "../support/scaleway/pages.rs"]
mod pages;
#[path = "../support/scaleway/registry.rs"]
mod registry;
#[path = "../support/scaleway/remote_read.rs"]
mod remote_read;
#[path = "../support/scaleway/routes.rs"]
mod routes;
#[path = "../support/scaleway/scalar.rs"]
mod scalar;
#[path = "../support/scaleway/signing.rs"]
mod signing;
#[path = "../support/scaleway/sse.rs"]
mod sse;
#[path = "../support/scaleway/storage.rs"]
mod storage;
#[path = "../support/scaleway/xml.rs"]
mod xml;

macro_rules! seeds {
    ($family:ident, [$($yes:literal),+], [$($no:literal),+]) => {
        #[test]
        fn $family(){
            let seeds: &[(&str,&[u8],bool)] = &[
                $(($yes,include_bytes!(concat!("../seeds/scaleway_",stringify!($family),"/",$yes,".seed")),true),)+
                $(($no,include_bytes!(concat!("../seeds/scaleway_",stringify!($family),"/",$no,".seed")),false),)+
            ];
            for &(name,bytes,accepted) in seeds {
                assert!((1..=replay::MAX_INPUT).contains(&bytes.len()));
                replay::run(bytes,$family::exercise);
                let line=bytes.strip_suffix(b"\n").expect("text fixture");
                // In SSE the last line terminator is part of the framing.
                let payload=if stringify!($family)=="sse" {bytes}else{line};
                assert_eq!($family::exercise(payload),accepted,"unexpected outcome for {name}");
            }
            // Only multipart accepts an empty file or an opaque binary byte
            // as its primary input. Empty text is also a valid Query value.
            let file = stringify!($family) == "forms";
            assert_eq!($family::exercise(b""), file, "empty input");
            assert_eq!($family::exercise(b"\xff"), file, "non-UTF-8 input");
        }
    };
}

seeds!(
    json,
    ["document", "finite", "spans"],
    ["duplicate", "exponent", "truncated"]
);
seeds!(
    scalar,
    ["duration", "exponent", "integer", "money", "timestamp"],
    ["opposite", "overflow"]
);
seeds!(xml, ["list"], ["duplicate", "leaf", "wrong"]);
seeds!(forms, ["filename", "nested"], ["collision", "reserved"]);
seeds!(sse, ["frames"], ["comments", "partial"]);
seeds!(
    routes,
    ["id", "name", "srn", "url", "zonal", "project"],
    ["other", "path", "unexpected", "duplicate", "foreign"]
);
seeds!(
    pages,
    ["numbered", "reset", "token", "deadline", "overflow"],
    ["negative", "retry", "url"]
);
seeds!(
    storage,
    ["checksum", "literal", "name", "plan", "tags", "policy"],
    ["invalid", "over", "scope", "unknown", "bad_checksum"]
);
seeds!(signing, ["object", "pairs", "share", "topic"], ["no_key"]);
seeds!(
    registry,
    [
        "challenge",
        "digest",
        "image",
        "index",
        "repository",
        "oci_image",
        "oci_index",
        "docker_image",
        "docker_list",
        "basic",
        "push",
        "tag"
    ],
    ["different", "duplicate", "mismatched", "bad_tag"]
);
seeds!(
    messages,
    [
        "fault",
        "queue",
        "redrive",
        "sns",
        "sqs",
        "topic",
        "delivery",
        "endpoints",
        "subscription"
    ],
    ["self", "wrong", "owner", "duplicate", "padding"]
);
seeds!(
    cockpit,
    [
        "alerts",
        "build",
        "echo",
        "exemplars",
        "export",
        "groups",
        "matrix",
        "metadata",
        "names",
        "notifications",
        "queued",
        "scopes",
        "search",
        "series",
        "silence",
        "silence_id",
        "silences",
        "status",
        "tags",
        "config",
        "federation",
        "logs",
        "metric",
        "query",
        "receivers",
        "rules",
        "tail",
        "trace"
    ],
    ["badlabel", "failed"]
);
seeds!(
    remote_read,
    ["miss", "sample", "selector"],
    ["limit", "outOfRange", "badname", "trailing", "wrongMetric"]
);
seeds!(
    ingestion,
    [
        "log_bin",
        "logs",
        "loki",
        "loki_bin",
        "metric_bin",
        "metrics",
        "prom_bin",
        "thrift_bin",
        "trace_bin",
        "traces",
        "typed",
        "zip_bin",
        "zipkin"
    ],
    ["badtime", "broken", "bad_metric"]
);
seeds!(
    generative,
    [
        "audio",
        "batch",
        "chat",
        "schema",
        "stream",
        "responses",
        "image",
        "file",
        "embedding",
        "rank"
    ],
    [
        "array",
        "collision",
        "duplicate",
        "other",
        "badfile",
        "badimage",
        "badpadding",
        "empty"
    ]
);
seeds!(
    control,
    [
        "empty",
        "expiry",
        "fields",
        "message",
        "object",
        "page",
        "permission",
        "quota"
    ],
    [
        "blank",
        "detail",
        "excess",
        "inconsistent",
        "other",
        "scope"
    ]
);
