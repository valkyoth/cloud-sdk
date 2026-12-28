# Scaleway services

Start with the [client guide](SCALEWAY_CLIENT.md) for a typed read, pages,
polling and approval. The crate has no default network client. Choose a
protocol feature, then a trusted transport. The SDK will not retry a
charged operation, follow arbitrary provider URLs or grant access to an
account simply because a request was constructed.

The locked scope contains **1,762 executable contracts**. The qualification
uses offline request and response fixtures in blocking, Send async and
local async modes. It does **not** mean all products were exercised in a
live account. See the [live evidence boundary](SCALEWAY_LIVE.md) and
[coverage ledger](SCALEWAY_COVERAGE.md) for the exact definitions and
exclusions, including 74 unlisted-only operations without SDK bindings.

The remote SDK includes Instance user-data management and IAM SCIM settings
and tokens. It does not access metadata from inside a VM or synchronize
users and groups as an identity provider. These are
[separate integrations](SCALEWAY_SCOPE_RESEARCH.md#additional-http-surfaces).

## Control plane

Enable `control` and start at `cloud_sdk_scaleway::control::`. The module
version is the API version, not the crate version. Select an interface and
operation explicitly. There are no `latest` fallbacks.

- **Experimental** counts customer SDK contracts outside the listed catalog.
  These require explicit `Intent::experimental()`, in addition to normal
  authorization and any product review. Alpha and beta alone do not mean
  experimental in this column.
- **Deprecated** means the source marks the individual operation deprecated.
  Prefer current alternatives where available. Both columns are subsets of
  Operations; the two flags can overlap. Use `find_operation` for an exact ID.
- For mandatory inputs, ownership restrictions, accepted shapes and limits,
  follow the guide for the product. Review the [field audit](SCALEWAY_PROJECTIONS.md)
  before assuming that every JSON value accepted by a raw schema is admitted.

<!-- services -->
| Product guide | Rust module | Operations | Experimental | Deprecated |
| --- | --- | ---: | ---: | ---: |
| [Account, annotations and search](SCALEWAY_ACCOUNT.md) | `account::v3` | 12 | 0 | 0 |
| [Account, annotations and search](SCALEWAY_ACCOUNT.md) | `annotations::v1` | 14 | 0 | 0 |
| [Account, annotations and search](SCALEWAY_ACCOUNT.md) | `search::v1alpha1` | 1 | 0 | 0 |
| [IAM and SSH keys](SCALEWAY_IAM.md); [Policies and federation](SCALEWAY_IAM_SECURITY.md) | `iam::v1alpha1` | 79 | 1 | 0 |
| [Billing, marketplace and partners](SCALEWAY_COMMERCIAL.md) | `billing::v2` | 16 | 16 | 0 |
| [Billing, marketplace and partners](SCALEWAY_COMMERCIAL.md) | `billing::v2beta1` | 11 | 0 | 0 |
| [Billing, marketplace and partners](SCALEWAY_COMMERCIAL.md) | `marketplace::v2` | 9 | 0 | 0 |
| [Billing, marketplace and partners](SCALEWAY_COMMERCIAL.md) | `partner::v1` | 7 | 0 | 0 |
| [Billing, marketplace and partners](SCALEWAY_COMMERCIAL.md) | `product_catalog::v2alpha1` | 1 | 0 | 0 |
| [Instances and autoscaling](SCALEWAY_COMPUTE.md) | `instance::v1` | 76 | 2 | 0 |
| [Instances and autoscaling](SCALEWAY_COMPUTE.md) | `instance::v2alpha1` | 79 | 1 | 0 |
| [Instances and autoscaling](SCALEWAY_COMPUTE.md) | `autoscaling::v1alpha2` | 9 | 1 | 1 |
| [Block Storage](SCALEWAY_BLOCK.md) | `block::v1` | 13 | 0 | 0 |
| [Block Storage](SCALEWAY_BLOCK.md) | `block::v1alpha1` | 14 | 0 | 1 |
| [File Storage](SCALEWAY_FILE.md) | `file::v1alpha1` | 12 | 0 | 0 |
| [Container and Artifact Registry](SCALEWAY_IMAGES.md) | `artifactregistry::v1alpha1` | 18 | 18 | 0 |
| [Container and Artifact Registry](SCALEWAY_IMAGES.md) | `registry::v1` | 12 | 0 | 0 |
| [VPC and IPAM](SCALEWAY_VPC.md) | `vpc::v2` | 37 | 2 | 0 |
| [VPC and IPAM](SCALEWAY_VPC.md) | `ipam::v1` | 9 | 0 | 0 |
| [Public Gateways](SCALEWAY_GATEWAYS.md) | `vpc_gw::v2` | 27 | 0 | 0 |
| [InterLink and site-to-site VPN](SCALEWAY_INTERLINK.md) | `interlink::v1beta1` | 23 | 0 | 0 |
| [InterLink and site-to-site VPN](SCALEWAY_INTERLINK.md) | `s2s_vpn::v1alpha1` | 27 | 0 | 0 |
| [Edge Services](SCALEWAY_EDGE.md) | `edge_services::v1beta1` | 61 | 12 | 0 |
| [Load Balancers](SCALEWAY_LB.md) | `lb::v1` | 58 | 1 | 1 |
| [Elastic Metal and Flexible IPs](SCALEWAY_METAL.md) | `baremetal::v1` | 35 | 0 | 0 |
| [Elastic Metal and Flexible IPs](SCALEWAY_METAL.md) | `baremetal::v3` | 4 | 0 | 0 |
| [Elastic Metal and Flexible IPs](SCALEWAY_METAL.md) | `flexible_ip::v1alpha1` | 11 | 0 | 0 |
| [Dedibox and VPS](SCALEWAY_DEDICATED.md) | `dedibox::v1` | 99 | 53 | 0 |
| [Dedibox and VPS](SCALEWAY_DEDICATED.md) | `vps::v1` | 12 | 12 | 0 |
| [Apple silicon](SCALEWAY_APPLE.md) | `apple_silicon::v1alpha1` | 26 | 0 | 0 |
| [Kubernetes](SCALEWAY_KUBE.md) | `k8s::v1` | 34 | 0 | 0 |
| [Functions, Containers and Jobs](SCALEWAY_SERVERLESS.md) | `functions::v1beta1` | 32 | 0 | 1 |
| [Functions, Containers and Jobs](SCALEWAY_SERVERLESS.md) | `containers::v1` | 22 | 0 | 0 |
| [Functions, Containers and Jobs](SCALEWAY_SERVERLESS.md) | `containers::v1beta1` | 29 | 0 | 29 |
| [Functions, Containers and Jobs](SCALEWAY_SERVERLESS.md) | `serverless_jobs::v1alpha1` | 14 | 0 | 0 |
| [Functions, Containers and Jobs](SCALEWAY_SERVERLESS.md) | `serverless_jobs::v1alpha2` | 19 | 0 | 0 |
| [Managed PostgreSQL and MySQL](SCALEWAY_RDB.md) | `rdb::v1` | 58 | 0 | 1 |
| [Redis](SCALEWAY_REDIS.md) | `redis::v1` | 23 | 0 | 0 |
| [MongoDB](SCALEWAY_MONGODB.md) | `mongodb::v1` | 26 | 0 | 0 |
| [MongoDB](SCALEWAY_MONGODB.md) | `mongodb::v1alpha1` | 22 | 0 | 0 |
| [Serverless SQL](SCALEWAY_SQL.md) | `serverless_sqldb::v1alpha1` | 10 | 0 | 0 |
| [OpenSearch](SCALEWAY_OPENSEARCH.md) | `searchdb::v1alpha1` | 15 | 0 | 0 |
| [Kafka](SCALEWAY_STREAMS.md) | `kafka::v1alpha1` | 13 | 0 | 0 |
| [Messaging and Queuing](SCALEWAY_MNQ.md); [NATS](SCALEWAY_STREAMS.md) | `mnq::v1beta1` | 26 | 0 | 0 |
| [Data Orchestrator](SCALEWAY_ANALYTICS.md) | `data_orchestrator::v1alpha2` | 13 | 0 | 0 |
| [Clusters for Apache Spark (Data Lab)](SCALEWAY_ANALYTICS.md) | `datalab::v1beta1` | 8 | 0 | 0 |
| [Data Warehouse](SCALEWAY_ANALYTICS.md) | `datawarehouse::v1beta1` | 19 | 0 | 0 |
| [RabbitMQ](SCALEWAY_RABBITMQ.md) | `messageq::v1alpha1` | 15 | 0 | 0 |
| [IoT Hub](SCALEWAY_IOT.md) | `iot::v1` | 36 | 0 | 2 |
| [DNS and domains](SCALEWAY_DNS.md) | `domain::v2beta1` | 55 | 0 | 0 |
| [Web Hosting](SCALEWAY_HOSTING.md) | `webhosting::v1` | 53 | 1 | 1 |
| [Transactional Email](SCALEWAY_EMAIL.md) | `transactional_email::v1alpha1` | 28 | 0 | 0 |
| [Mailbox](SCALEWAY_MAILBOX.md) | `mailbox::v1alpha1` | 24 | 0 | 0 |
| [Cockpit and DataViz](SCALEWAY_MONITORING.md) | `cockpit::v1` | 42 | 0 | 9 |
| [Cockpit and DataViz](SCALEWAY_MONITORING.md) | `dataviz::v1alpha1` | 19 | 19 | 0 |
| [Audit Trail and Environmental Footprint](SCALEWAY_AUDIT.md) | `audit_trail::v1alpha1` | 25 | 0 | 0 |
| [Audit Trail and Environmental Footprint](SCALEWAY_AUDIT.md) | `environmental_footprint::v1alpha1` | 3 | 0 | 0 |
| [Key Manager and Secret Manager](SCALEWAY_VAULT.md) | `key_manager::v1alpha1` | 24 | 0 | 0 |
| [Key Manager and Secret Manager](SCALEWAY_VAULT.md) | `secret_manager::v1beta1` | 22 | 3 | 0 |
| [Quantum as a Service](SCALEWAY_QAAS.md) | `qaas::v1alpha1` | 32 | 0 | 0 |
| [Generative APIs - Dedicated Deployment (Dedicated Inference)](SCALEWAY_INFERENCE.md) | `inference::v1` | 16 | 0 | 0 |
| [Generative APIs consumption limits](SCALEWAY_INFERENCE.md) | `generative_apis::v1` | 2 | 0 | 0 |
| **Control total** | | 1591 | 142 | 46 |

## Data planes

Choose the feature for the protocol; `control` alone does not include them.
Wire combinations and different content types are not extra API rows.
Log tail needs a trusted WebSocket connector supplied by the caller.

| Protocol guide | Feature | Operations |
| --- | --- | ---: |
| [Queries and administration](SCALEWAY_COCKPIT.md); [Log tail](SCALEWAY_LOG_TAIL.md) | `cockpit` | 56 |
| [Audio and batch](SCALEWAY_GENERATIVE_BATCH.md) | `generative` | 6 |
| [Generative JSON](SCALEWAY_GENERATIVE.md) | `generative` | 5 |
| [Server-sent events](SCALEWAY_GENERATIVE_STREAMS.md) | `generative` | 3 |
| [Metrics, logs and traces](SCALEWAY_INGESTION.md) | `ingestion` | 7 |
| [Queues](SCALEWAY_QUEUES.md) | `queues` | 14 |
| [OCI Distribution](SCALEWAY_REGISTRY.md) | `registry` | 9 |
| [Prometheus Remote Read](SCALEWAY_REMOTE_READ.md) | `remote-read` | 1 |
| [Object Storage](SCALEWAY_STORAGE.md) | `s3` | 57 |
| [Topics and Events](SCALEWAY_TOPICS.md) | `topics` | 13 |
| **Data-plane total** | | 171 |
<!-- end services -->

The [protocol inventory](SCALEWAY_PROTOCOL_INVENTORY.md) distinguishes
provider-compatible subsets from upstream protocols. The three streaming
variants count separately from their non-streaming counterparts. A network
adapter is not an implicit payment, access or storage authorization.

The coverage check compares this index with the pinned contracts. Run
`python3 scripts/check_scaleway_services.py --print` to review updated tables
after an intentional change; do not edit the counts independently.
