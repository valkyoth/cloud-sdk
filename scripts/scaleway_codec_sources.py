"""Exact public C65a/C66 codec evidence. Never derive targets from Markdown."""

import re
from typing import NamedTuple
from urllib.parse import urlsplit

from scaleway_protocol_sources import RAW


class Pin(NamedTuple):
    """One reviewed file: canonical raw HTTPS address and exact byte identity."""

    label: str
    url: str
    size_bytes: int
    sha256: str


COCKPIT = f"{RAW}/scaleway/docs-content/df311cdabe774a10d7d621c132aaf8df4dee892c/pages/cockpit"
PROM_DOCS = f"{RAW}/prometheus/docs/2397028e2a89442aa38efd02d61b3c7cdff32b96/docs"
PROM = f"{RAW}/prometheus/prometheus/v3.5.0"
MIMIR = f"{RAW}/grafana/mimir/mimir-2.16.0/pkg/distributor"
LOKI = f"{RAW}/grafana/loki/v3.5.0/pkg"
OTLP = f"{RAW}/open-telemetry/opentelemetry-proto/v1.7.0/opentelemetry/proto"
COLLECTOR = f"{RAW}/open-telemetry/opentelemetry-collector/v0.124.0/receiver"
CONTRIB = f"{RAW}/open-telemetry/opentelemetry-collector-contrib/v0.124.1/receiver"
ZIPKIN = f"{RAW}/openzipkin/zipkin-api/069ec8d1c7b58578d338b39f60abb211b7212618"

INGESTION = (
    Pin("Scaleway OTLP metrics and logs", f"{COCKPIT}/how-to/send-metrics-logs-to-cockpit-with-otlp.mdx",
        10064, "1a93571f14bd74e43c3bbb769951eff8ad2bbcfd02a3d0631aafdf39a494f552"),
    Pin("Scaleway traces HTTP path", f"{COCKPIT}/how-to/activate-push-traces.mdx",
        3324, "5c7a3ae0680f899bae1f29f638a96c84ab48d1a0a87ded1b5c1c8bd6d430a384"),
    Pin("Scaleway token permissions and cost", f"{COCKPIT}/how-to/create-token.mdx",
        2530, "8dd245a0e8cd84da0821a333777c77fd6663a5063255e045583405cd9d9f99ae"),
    Pin("Scaleway token headers", f"{COCKPIT}/troubleshooting/pusher-does-not-support-custom-http-headers.mdx",
        1213, "9dacfb15b87b467d50eb55f2c07c3c2e1196d00efc099690f92bafe9a6f6f467"),
    Pin("Scaleway usage and quotas", f"{COCKPIT}/reference-content/understanding-cockpit-usage.mdx",
        6331, "c4c01f88895ddd8357f9454598ce6e159bc5e36231677e5e1a692c32e27055fd"),
    Pin("Prometheus Remote Write v1", f"{PROM_DOCS}/specs/prw/remote_write_spec.md",
        15730, "9e50960abf9f566bf94da50a4b2e8cb8a82cc7c978052fbd607d8a1fa7bbf389"),
    Pin("Prometheus remote.proto", f"{PROM}/prompb/remote.proto",
        3429, "489d69b2a18db3394dc471ca9d4acf984f202b90b7fc89cdd6df605fb29135cb"),
    Pin("Prometheus types.proto", f"{PROM}/prompb/types.proto",
        6992, "e89cd64c7b7131c3fc5305272c0716ba203636795a8e4e55bdec64c92106bbfe"),
    Pin("Mimir v1 push handler", f"{MIMIR}/push.go",
        13003, "f8633dfdcffbdfba2f9d0068a73d3d81d52b42d1f8bc89db50a64982aa3b82f3"),
    Pin("Mimir OTLP media and responses", f"{MIMIR}/otel.go",
        20961, "9a6c021f47bc55dd7410b69b64fa557f11ec227116614772a0c7336c27edf0c1"),
    Pin("Loki push.proto", f"{LOKI}/push/push.proto",
        1465, "47456eccd4f53369c8abf26d490058b48ed0b02c41a76e1fdc1b0ff8bc594aee"),
    Pin("Loki OTLP media", f"{LOKI}/loghttp/push/otlp.go",
        18125, "b4552cd0f2454382d821af58cae26b3ac482bb2fb718d37c225fe49a8dc4c4f1"),
    Pin("Loki success statuses", f"{LOKI}/distributor/http.go",
        4108, "16ce8f6f5b87878a45273bdd77e37f15557495f7fc08aaafb0baeb50d28c2c77"),
    Pin("OTLP common.proto", f"{OTLP}/common/v1/common.proto",
        4692, "f9eba928880a84964aedf178c34d0ac6245eb4a520d7cab383f932b4bcbca4ad"),
    Pin("OTLP resource.proto", f"{OTLP}/resource/v1/resource.proto",
        1662, "be315021ab29992f38555a42fd4e0b15a761b13359c5f8d54c918eec55586715"),
    Pin("OTLP metrics.proto", f"{OTLP}/metrics/v1/metrics.proto",
        30882, "f54b7bdc4effc6c8cc9b01dff316e3aca19341479bec42cb72adc53e23e3663a"),
    Pin("OTLP metrics service", f"{OTLP}/collector/metrics/v1/metrics_service.proto",
        3388, "2bb3c6adee5f7609c8a32c5e4b1ec57057320015e298e9cf136699a42abc24d7"),
    Pin("OTLP logs.proto", f"{OTLP}/logs/v1/logs.proto",
        9502, "91e42ca14a09f7de338a7870583319445fcf5b9d9e7090effa4a52958f603ca8"),
    Pin("OTLP logs service", f"{OTLP}/collector/logs/v1/logs_service.proto",
        3401, "0252687fc8f59d139ced709d383e83678e9bd4957bdbe76077242f1c32363fa5"),
    Pin("OTLP trace.proto", f"{OTLP}/trace/v1/trace.proto",
        15963, "94b0201460115874b71a0316ea7f9329f222a1afec9f811251f3a98c25bb5b45"),
    Pin("OTLP TraceService.Export", f"{OTLP}/collector/trace/v1/trace_service.proto",
        3407, "03c8cc4e3e101087d884392d6eda32152ad5cd696e6344f50deaa59804a75c7a"),
    Pin("Jaeger Batch IDL", f"{RAW}/jaegertracing/jaeger-idl/v0.5.0/thrift/jaeger.thrift",
        4504, "745e62946cbe5f17e299d1306d182fdecfca9a27c73327408e378ef20b43367d"),
    Pin("Apache binary Thrift", f"{RAW}/apache/thrift/v0.22.0/doc/specs/thrift-binary-protocol.md",
        10167, "4c0247e3661886be482e10f4e2e3ad7261757f72e4071a0fd347001491ed4194"),
    Pin("Tempo receiver versions", f"{RAW}/grafana/tempo/v2.8.0/go.mod",
        21995, "ad7413d2d9290b7c4d96433977d1a0a21710b4396bcc5aa97609614defe6e8be"),
    Pin("Collector OTLP HTTP responses", f"{COLLECTOR}/otlpreceiver/otlphttp.go",
        7614, "91faf9898669649acbca7c9b306f8b35b67ee7a76e34877379c9392a4b087b0f"),
    Pin("Collector Jaeger HTTP", f"{CONTRIB}/jaegerreceiver/trace_receiver.go",
        11122, "68df48c701f162203a0aff824241c33880cae30fd4ad4a21e1d0d739f5118f72"),
    Pin("Zipkin v2 REST API", f"{ZIPKIN}/zipkin2-api.yaml",
        21611, "82071a1a291828fae6e58f693915ad3be6248485b9368056439dcc0165c30b91"),
    Pin("Zipkin ListOfSpans schema", f"{ZIPKIN}/zipkin.proto",
        9941, "8b73a4c3b2080e7faee84876f056d3307c68f40ec07567d6c24ce1530613c188"),
    Pin("Collector Zipkin HTTP", f"{CONTRIB}/zipkinreceiver/trace_receiver.go",
        8199, "9865218d7d005affa6156989525366286b0e3f3065cd5bf3bfa24c82f2cea4b1"),
    Pin("Snappy raw block format", f"{RAW}/google/snappy/1.2.2/format_description.txt",
        4388, "66e33c4190e7be39477864d58ad7b581ca0e65e9aca4e97e91db45256ee9a203"),
)

REMOTE_READ = (
    Pin("Prometheus Remote Read client", f"{PROM}/storage/remote/client.go",
        15518, "ecc0500c7bc3480895264a86ca9c8b0728978da1aaaf4018874af9d2128d8990"),
    Pin("Prometheus Remote Read API", f"{PROM}/docs/querying/remote_read_api.md",
        860, "ca42719612cf07dd6e247f83daad53c0be76d1f82d3ba8fe2ce30a1494a48380"),
    Pin("Prometheus data model", f"{PROM_DOCS}/concepts/data_model.md",
        3643, "03d8b2c8441c12daadad073fbc5ed527d3e36030d39fa62dfa17368ff701d6d2"),
)

CODEC_URLS = frozenset(pin.url for pin in INGESTION + REMOTE_READ)


def admitted(url: str) -> bool:
    """Exact membership first; reject accidental floating revisions in the lock too."""
    if url not in CODEC_URLS:
        return False
    path = urlsplit(url).path
    parts = path.removeprefix("/").split("/")
    return (url == "https://raw.githubusercontent.com" + path and len(parts) >= 4
            and all(part not in {".", ".."} and re.fullmatch(r"[\w.-]+", part, re.ASCII) for part in parts)
            and re.fullmatch(r"[a-f0-9]{40}|(?:v|mimir-)?[0-9]+\.[0-9]+\.[0-9]+", parts[2]) is not None)
