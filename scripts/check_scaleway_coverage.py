#!/usr/bin/env python3
"""Regenerate the Scaleway source denominator; never infer support from source membership."""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import subprocess
import sys

from check_scaleway_inventory import DIRECTORY, LOCK, Sources, build_parser
import check_scaleway_protocols as protocols
from scaleway_compatibility import aws_model, require
from scaleway_field_graph import aws_graph, canonical, fingerprint, operation_graph
from scaleway_inventory import load_json, operations, parse_schema
from scaleway_ownership import locality, operation_key, owner
from scaleway_protocol_sources import URLS, VERSIONS
from scaleway_source_fetch import InventoryError
from scaleway_scope import reviewed
from scaleway_pagination import profile
from scaleway_risk import effect

SUPPLEMENTS = {
    "s3": ("s3", "buckets", "objects", "multipart", "signature", "aws-s3"),
    "sqs": ("sqs", "queue-endpoint", "aws-sqs"),
    "sns": ("sns", "topic-endpoint", "aws-sns"),
    "registry": ("registry", "push", "pull", "oci"),
    "cockpit": ("cockpit", "limits", "otlp", "mimir", "loki", "tempo", "prometheus", "alertmanager"),
    "generative_apis": ("ai", "models", "batches", "audio", "rates"),
    "inference": ("inference",), "audit_trail": ("audit",),
}

LEDGER = DIRECTORY / "contracts.jsonl"
MODES = ("blocking", "send", "local")


def schemas(control: dict):
    control, supplements = reviewed(control)
    records = {record["url"]: record for record in control["sources"]}
    source = Sources(DIRECTORY)
    for entry in control["entries"]:
        if "schema_url" not in entry:
            require(entry["disposition"] == "data-plane-review", "missing product schema")
            continue
        url = entry["schema_url"]
        schema = parse_schema(source.get(url, records[url]))
        require(operations(entry, schema) == entry["operations"], "operation manifest out of date")
        yield entry, schema
    yield from supplements


def control_contracts(control: dict):
    registered = set()
    for entry, schema in schemas(control):
        for op in entry["operations"]:
            key = operation_key(entry, op)
            method, path = op["method"], op["path"]
            graph = operation_graph(schema, path, method)
            source = graph["operation"]
            ai = entry["family"] == "generative_apis" and entry["interface"] == "OpenaiApi"
            host = "api.scaleway.ai" if ai else "api.scaleway.com"
            if entry["disposition"] == "supported":
                wire = (host, method, path)
                require(wire not in registered, "duplicate provider operation")
                registered.add(wire)
                require(source["servers"] == [{"url": "https://" + host}], f"authority review: {key}")
                require(source["auth"] == ([] if ai else [{"scaleway": []}]), f"auth review: {key}")
            checkpoint = owner(entry, op)
            contract = dict(id=key, owner=checkpoint, disposition=entry["disposition"],
                            source=entry["schema_url"], authority=host, method=method, path=path,
                            locality=locality(path), deprecated=op["deprecated"],
                            auth="bearer" if ai else "X-Auth-Token",
                            responses=sorted(schema["paths"][path][method.lower()]["responses"]))
            if entry.get("experimental"):
                contract["stability"] = "experimental"
            if checkpoint:
                contract["progress"] = profile(schema, op, ai=ai)
                contract["effect"] = effect(entry, schema, op, schema["paths"][path][method.lower()])
            yield contract, graph
            if ai and checkpoint and any(k.endswith("/properties/stream") for k in graph):
                yield (contract | dict(id=key + "/sse", owner=74),
                       graph | {"protocol": {"media": "text/event-stream", "terminal": "[DONE]"}})


def subscription_support(product: dict, row: dict) -> tuple[str, None]:
    # Scaleway lists the action, but not a single writable Subscription attribute.
    # Fail on changes so even the first permitted input requires a new decision.
    attributes = product["attributes"]["Subscription attributes"]
    expected = {"DeliveryPolicy", "FilterPolicy", "RawMessageDelivery",
                "RedrivePolicy", "SubscriptionRoleArn"}
    require(row["name"] == "SetSubscriptionAttributes" and row["owner"] == 56
            and row["request"]["AttributeName"]["support"] == "P"
            and set(attributes) == expected
            and all(a["support"] == "N" for a in attributes.values()),
            "review changed SNS subscription attribute support")
    return "no-supported-input", None


# Broad Cockpit method lists are not Cartesian products. For these exact
# pairs the pinned Loki/Mimir routers have no handler. See SCALEWAY_COCKPIT.
UNMATCHED = frozenset({
    "cockpit/metrics/POST/prometheus/api/v1/label/*",
    "cockpit/metrics/POST/prometheus/api/v1/metadata",
    "cockpit/metrics/GET/prometheus/api/v1/read",
    "cockpit/metrics/POST/prometheus/api/v1/status/buildinfo",
    "cockpit/metrics/POST/prometheus/api/v1/rules",
    "cockpit/metrics/DELETE/prometheus/api/v1/rules",
    "cockpit/metrics/POST/prometheus/api/v1/alerts",
    "cockpit/metrics/DELETE/prometheus/api/v1/alerts",
    "cockpit/metrics/POST/prometheus/config/v1/rules",
    "cockpit/metrics/DELETE/prometheus/config/v1/rules",
    "cockpit/logs/POST/loki/api/v1/tail",
    "cockpit/logs/POST/loki/api/v1/rules",
    "cockpit/logs/DELETE/loki/api/v1/rules",
    "cockpit/logs/POST/api/prom/rules",
    "cockpit/logs/DELETE/api/prom/rules",
    "cockpit/logs/POST/prometheus/api/v1/rules",
    "cockpit/logs/DELETE/prometheus/api/v1/rules",
    "cockpit/logs/POST/prometheus/api/v1/alerts",
    "cockpit/logs/DELETE/prometheus/api/v1/alerts",
})


GRPC_EXPORT = "cockpit/traces/POST/opentelemetry.proto.collector.trace.v1.TraceService/Export"


def cockpit_contracts(product: dict):
    seen = set()
    for row in product["endpoints"]:
        key = "cockpit/" + row["kind"] + "/" + row["method"] + row["path"]
        require(key not in seen and row["owner"] in (65, 66), "duplicate or unknown Cockpit route")
        seen.add(key)
        checkpoint, status = row["owner"], "supported"
        if key in UNMATCHED:
            require(checkpoint == 65, "incorrect owner for unsupported Cockpit route")
            checkpoint, status = None, "no-upstream-route"
        if key == GRPC_EXPORT:
            require(checkpoint == 66, "incorrect owner for Cockpit gRPC export")
            checkpoint, status = None, "native-grpc"
        yield dict(id=key, source=URLS["cockpit"], authority=row["authority"],
                   auth=product["auth"], owner=checkpoint, path=row["path"],
                   method=row["method"], disposition=status), {"provider": row}
    require(UNMATCHED.issubset(seen) and GRPC_EXPORT in seen, "Cockpit method exclusions changed")


def protocol_contracts(lock: dict):
    source = Sources(protocols.PROTOCOLS)
    records = {s["url"]: s for s in lock["sources"]}
    for kind, product in lock["products"].items():
        if kind == "generative":
            continue  # These rows have OpenAPI identities, including the SSE variants.
        if kind in VERSIONS:
            url = URLS["aws-" + kind]
            model = aws_model(kind, source.get(url, records[url]))
            for row in product["actions"]:
                action = row.get("standard", row["name"])
                status = row.get("status", "supported")
                checkpoint = row["owner"]
                if kind == "sns" and action == "SetSubscriptionAttributes":
                    status, checkpoint = subscription_support(product, row)
                graph = aws_graph(model, action)
                graph["provider"] = row
                for direction in ("request", "response"):
                    for name, field in row.get(direction, {}).items():
                        graph[f"provider/{direction}/{name}"] = field
                for table, fields in product.get("attributes", {}).items():
                    for name, field in fields.items():
                        graph[f"provider/attribute/{table}/{name}"] = field
                yield dict(id=f"{kind}/{VERSIONS[kind]}/{action}", source=URLS[kind],
                           authority=product["authority"], auth=product["auth"], owner=checkpoint,
                           disposition=status, path=row.get("uri", "/"),
                           method=row.get("method", "POST")), graph
        elif kind == "registry":
            for row in product["endpoints"]:
                for method in row["methods"]:
                    yield dict(id=f"registry/v2/{method}/{row['standard']}", source=URLS["registry"],
                               authority=product["authority"], auth=product["auth"], owner=row["owner"],
                               disposition="supported" if row["owner"] else "upstream-only",
                               path=row["uri"], method=method), {"oci": row}
        elif kind == "cockpit":
            yield from cockpit_contracts(product)
        else:
            raise InventoryError(f"unassigned compatibility family: {kind}")


def contracts():
    build_parser()
    control = load_json(LOCK.read_bytes())
    protocols_lock = protocols.verify()
    digests = {record["url"]: record["sha256"] for record in protocols_lock["sources"]}
    require({name for names in SUPPLEMENTS.values() for name in names} == URLS.keys(),
            "unassigned supplementary contracts")
    for pairs in (control_contracts(control), protocol_contracts(protocols_lock)):
        for contract, graph in pairs:
            family = contract["id"].split("/", 1)[0]
            if contract["authority"] == "api.scaleway.com" and family in {"registry", "cockpit"}:
                # Identically named management families are not data-plane clients.
                yield contract, graph
                continue
            for name in SUPPLEMENTS.get(family, ()):
                graph["evidence/" + name] = {"url": URLS[name], "sha256": digests[URLS[name]]}
            yield contract, graph


def summarize(pairs, show: str | None = None) -> dict:
    entries = {}
    for contract, graph in pairs:
        key = contract["id"]
        require(key not in entries, f"duplicate contract identity {key}")
        required = contract["disposition"] == "supported"
        require(bool(contract["owner"]) == required, f"missing or incorrect owner {key}")
        row = dict(contract, fields=len(graph), contract_sha256=fingerprint([contract, graph]),
                   required_modes=list(MODES) if required else [])
        entries[key] = row
        if key == show:
            sys.stdout.buffer.write(canonical({"row": row, "declarations": graph}) + b"\n")
    require(entries and (not show or show in entries), "empty ledger or unknown contract")
    return entries


def verify_links(entries: dict, evidence: dict, *, complete: bool) -> None:
    required = {key for key, row in entries.items() if row["owner"]}
    require(evidence.keys() <= required, "coverage for unadmitted operation")
    for key, links in evidence.items():
        row = entries[key]
        require(links == {"owner": row["owner"], "contract_sha256": row["contract_sha256"],
                          "modes": list(MODES)}, f"stale or incomplete execution links: {key}")
    if complete and required != evidence.keys():
        missing = sorted(required - evidence.keys())
        raise InventoryError(f"{len(missing)} operations without execution evidence, first: {missing[0]}")


def encode(entries: dict) -> bytes:
    return b"".join(canonical(entries[key]) + b"\n" for key in sorted(entries))


def verify(*, write: bool = False, complete: bool = False, show: str | None = None) -> dict:
    entries = summarize(contracts(), show=show)
    expected = encode(entries)
    if write:
        LEDGER.write_bytes(expected)
    else:
        require(LEDGER.stat().st_size == len(expected) and LEDGER.read_bytes() == expected,
                "Scaleway source ledger is stale; review --show and regenerate explicitly")
    # Implementation evidence must come from checked code, never the source ledger itself.
    if not write:
        from generate_scaleway_control import generate
        from check_scaleway_control_execution import measure, verified, REPORT, MAXIMUM
        from check_scaleway_protocol_execution import combined
        bindings = verified(generate(entries))
        if complete:
            from provider_drift_model import read_bounded_bytes
            require(measure(bindings) == read_bounded_bytes(REPORT, "control fixtures", MAXIMUM),
                    "control evidence no longer matches replay")
        evidence = combined(bindings, replay=complete)
        verify_links(entries, evidence, complete=complete)
    return entries


def main() -> int:
    cli = argparse.ArgumentParser(description=__doc__)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--write", action="store_true", help="explicitly regenerate source ledger only")
    mode.add_argument("--require-complete", action="store_true")
    mode.add_argument("--show", help="print exact declaration graph by stable operation identity")
    args = cli.parse_args()
    try:
        entries = verify(write=args.write, complete=args.require_complete, show=args.show)
        if not args.show:
            counts = Counter(row["disposition"] for row in entries.values())
            print(f"Scaleway contracts (source scope, not implementation): {dict(counts)}")
            if args.require_complete:
                supported = sum(1 for row in entries.values() if row["owner"])
                print(f"Scaleway: {supported} executable contracts replayed in all three modes.")
            print("Ledger SHA-256:", hashlib.sha256(encode(entries)).hexdigest())
    except (OSError, ValueError, TypeError, KeyError, IndexError, RecursionError, subprocess.SubprocessError) as error:
        print(f"Scaleway contracts: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
