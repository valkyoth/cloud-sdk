"""Reviewed public data-plane sources. No URLs are taken from document contents."""

DOC_REV = "df311cdabe774a10d7d621c132aaf8df4dee892c"
MODEL_REV = "90ffd2092716bd2792a7eceb0dedfb59af833496"
DOCS = {
    "s3": "object-storage/api-clients/s3-api-support",
    "buckets": "object-storage/api-clients/bucket-operations",
    "objects": "object-storage/api-clients/object-operations",
    "multipart": "object-storage/objects/multipart-uploads",
    "signature": "object-storage/access-control/aws4-signature",
    "sqs": "queues/reference-content/queues-support",
    "queue-endpoint": "queues/api-cli/connect-aws-cli",
    "sns": "topics-and-events/reference-content/topics-and-events-support",
    "topic-endpoint": "topics-and-events/api-cli/connect-aws-cli",
    "registry": "container-registry/how-to/connect-docker-cli",
    "push": "container-registry/how-to/push-images",
    "pull": "container-registry/how-to/pull-images",
    "cockpit": "cockpit/reference-content/cockpit-supported-endpoints",
    "limits": "cockpit/reference-content/cockpit-limitations",
    "ai": "generative-apis/api-cli/openai-compatibility",
    "models": "generative-apis/api-cli/using-models-api",
    "batches": "generative-apis/model-capabilities/use-batch-processing",
    "audio": "generative-apis/model-capabilities/query-audio-models",
    "rates": "generative-apis/costs-and-limits/rate-limits",
    "inference": "generative-apis/deployments/configure-autoscaling",
    "audit": "audit-trail/reference-content/adt-supported-endpoints",
}
RAW = "https://raw.githubusercontent.com"
VERSIONS = {"s3": "2006-03-01", "sqs": "2012-11-05", "sns": "2010-03-31"}
PROVIDER = {name: f"{RAW}/scaleway/docs-content/{DOC_REV}/pages/{path}.mdx"
            for name, path in DOCS.items()}
STANDARDS = {
    **{f"aws-{name}": f"{RAW}/boto/botocore/{MODEL_REV}/botocore/data/{name}/{date}/service-2.json"
       for name, date in VERSIONS.items()},
    "oci": f"{RAW}/opencontainers/distribution-spec/v1.1.1/spec.md",
    "otlp": f"{RAW}/open-telemetry/opentelemetry-proto/v1.7.0/docs/specification.md",
    "prometheus": f"{RAW}/prometheus/prometheus/v3.5.0/docs/querying/api.md",
    "alertmanager": f"{RAW}/prometheus/alertmanager/v0.28.1/api/v2/openapi.yaml",
    "loki": f"{RAW}/grafana/loki/v3.5.0/docs/sources/reference/loki-http-api.md",
    "tempo": f"{RAW}/grafana/tempo/v2.8.0/docs/sources/tempo/api_docs/_index.md",
    "mimir": f"{RAW}/grafana/mimir/mimir-2.16.0/docs/sources/mimir/references/http-api/index.md",
}
URLS = {**PROVIDER, **STANDARDS}
