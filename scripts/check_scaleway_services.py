#!/usr/bin/env python3
"""Check the user-facing service index against the reviewed Scaleway contracts."""

from __future__ import annotations

import argparse
from collections import defaultdict
import sys

from check_scaleway_coverage import LEDGER, MODES
from provider_drift_model import read_bounded_bytes
from scaleway_compatibility import require
from scaleway_inventory import ROOT, load_json

INDEX = ROOT / "docs/SCALEWAY_SERVICES.md"
# Each field here is deliberate. Do not silently give an unknown product
# a documentation link or equate two different wire protocols.
GUIDES = {
    "account annotations search": "Account, annotations and search:ACCOUNT",
    "iam": "IAM and SSH keys:IAM;Policies and federation:IAM_SECURITY",
    "billing marketplace partner product_catalog": "Billing, marketplace and partners:COMMERCIAL",
    "instance autoscaling": "Instances and autoscaling:COMPUTE",
    "block": "Block Storage:BLOCK",
    "file": "File Storage:FILE",
    "artifactregistry registry": "Container and Artifact Registry:IMAGES",
    "vpc ipam": "VPC and IPAM:VPC",
    "vpc_gw": "Public Gateways:GATEWAYS",
    "interlink s2s_vpn": "InterLink and site-to-site VPN:INTERLINK",
    "edge_services": "Edge Services:EDGE",
    "lb": "Load Balancers:LB",
    "baremetal flexible_ip": "Elastic Metal and Flexible IPs:METAL",
    "dedibox vps": "Dedibox and VPS:DEDICATED",
    "apple_silicon": "Apple silicon:APPLE",
    "k8s": "Kubernetes:KUBE",
    "functions containers serverless_jobs": "Functions, Containers and Jobs:SERVERLESS",
    "rdb": "Managed PostgreSQL and MySQL:RDB",
    "redis": "Redis:REDIS",
    "mongodb": "MongoDB:MONGODB",
    "serverless_sqldb": "Serverless SQL:SQL",
    "searchdb": "OpenSearch:OPENSEARCH",
    "kafka": "Kafka:STREAMS",
    "mnq": "Messaging and Queuing:MNQ;NATS:STREAMS",
    "data_orchestrator": "Data Orchestrator:ANALYTICS",
    "datalab": "Clusters for Apache Spark (Data Lab):ANALYTICS",
    "datawarehouse": "Data Warehouse:ANALYTICS",
    "messageq": "RabbitMQ:RABBITMQ",
    "iot": "IoT Hub:IOT",
    "domain": "DNS and domains:DNS",
    "webhosting": "Web Hosting:HOSTING",
    "transactional_email": "Transactional Email:EMAIL",
    "mailbox": "Mailbox:MAILBOX",
    "cockpit dataviz": "Cockpit and DataViz:MONITORING",
    "audit_trail environmental_footprint": "Audit Trail and Environmental Footprint:AUDIT",
    "key_manager secret_manager": "Key Manager and Secret Manager:VAULT",
    "qaas": "Quantum as a Service:QAAS",
    "inference": "Generative APIs - Dedicated Deployment (Dedicated Inference):INFERENCE",
    "generative_apis": "Generative APIs consumption limits:INFERENCE",
}
PROTOCOLS = {
    (24, 25, 26, 27): ("s3", "Object Storage:STORAGE"),
    (29,): ("registry", "OCI Distribution:REGISTRY"),
    (55,): ("queues", "Queues:QUEUES"),
    (56,): ("topics", "Topics and Events:TOPICS"),
    (65,): ("cockpit", "Queries and administration:COCKPIT;Log tail:LOG_TAIL"),
    (66,): ("ingestion", "Metrics, logs and traces:INGESTION"),
    (72,): ("generative", "Generative JSON:GENERATIVE"),
    (73,): ("generative", "Audio and batch:GENERATIVE_BATCH"),
    (74,): ("generative", "Server-sent events:GENERATIVE_STREAMS"),
}
REMOTE = "cockpit/metrics/POST/prometheus/api/v1/read"


def links(spec: str) -> str:
    pieces = spec.split(";")
    return "; ".join(f"[{label}](SCALEWAY_{slug}.md)" for label, slug in
                     (pair.split(":") for pair in pieces))


def counts(group: list) -> str:
    return (f"{len(group)} | {sum(r.get('stability') == 'experimental' for r in group)} | "
            f"{sum(r['deprecated'] for r in group)}")


def table(records: list[dict]) -> str:
    seen, groups, data = set(), defaultdict(list), defaultdict(list)
    by_owner = {n: spec for owners, spec in PROTOCOLS.items() for n in owners}
    require(len(by_owner) == sum(map(len, PROTOCOLS)), "duplicate protocol owner")
    for row in records:
        key = row["id"]
        require(key not in seen, "duplicate Scaleway identity")
        seen.add(key)
        require(bool(row["owner"]) == (row["disposition"] == "supported"), "unassigned service")
        if not row["owner"]:
            continue
        require(row["required_modes"] == list(MODES), "incomplete operation modes")
        if row["authority"] == "api.scaleway.com":
            family, version, _, _ = key.split("/")
            require(row["owner"] not in by_owner, "unexpected control service")
            groups[family, version].append(row)
        elif key == REMOTE:
            require(row["owner"] == 65, "wrong remote-read owner")
            data["remote-read", "Prometheus Remote Read:REMOTE_READ"].append(row)
        else:
            require(row["owner"] in by_owner, "unclassified data product")
            data[by_owner[row["owner"]]].append(row)
    control = [row for group in groups.values() for row in group]
    require(counts(control) == "1591 | 142 | 46", "control capability totals changed")
    require(len(data) == len(PROTOCOLS) + 1 and sum(map(len, data.values())) == 171,
            "data-plane capability totals changed")
    result = [
        "| Product guide | Rust module | Operations | Experimental | Deprecated |",
        "| --- | --- | ---: | ---: | ---: |",
    ]
    reviewed = set()
    for families, guide in GUIDES.items():
        for family in families.split():
            versions = sorted(v for f, v in groups if f == family)
            require(versions and family not in reviewed, f"unmatched service guide: {family}")
            reviewed.add(family)
            for version in versions:
                result.append(f"| {links(guide)} | `{family}::{version}` | {counts(groups[family, version])} |")
    require(reviewed == {k[0] for k in groups}, "missing service guide")
    result.append(f"| **Control total** | | {counts(control)} |")
    result.extend(["", "## Data planes", "",
                   "Choose the feature for the protocol; `control` alone does not include them.",
                   "Wire combinations and different content types are not extra API rows.",
                   "Log tail needs a trusted WebSocket connector supplied by the caller.", "",
                   "| Protocol guide | Feature | Operations |", "| --- | --- | ---: |"])
    for (feature, guide), group in sorted(data.items()):
        result.append(f"| {links(guide)} | `{feature}` | {len(group)} |")
    result.append("| **Data-plane total** | | 171 |")
    return "\n".join(result)


def read() -> list[dict]:
    return [load_json(line) for line in read_bounded_bytes(LEDGER, "contracts", 16 << 20).splitlines()]


def main() -> None:
    cli = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    cli.add_argument("--print", action="store_true", help="print the exact tables for review")
    args = cli.parse_args()
    expected = table(read())
    if args.print:
        print(expected)
        return
    page = read_bounded_bytes(INDEX, "Scaleway services", 64 << 10).decode()
    before, marker, after = page.partition("<!-- services -->\n")
    tables, end, extra = after.partition("\n<!-- end services -->")
    require(marker and end and tables == expected and not any(
        p.startswith("|") or "<!--" in p for p in (before + extra).splitlines()
    ), "Scaleway services changed: review --print output")
    print("Scaleway service guides match control and data-plane coverage.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Scaleway services: {error}", file=sys.stderr)
        raise SystemExit(1) from None
