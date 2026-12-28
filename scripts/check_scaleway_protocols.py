#!/usr/bin/env python3
"""Verify the Scaleway protocol inventory without calling a service or using credentials."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import sys

from check_scaleway_inventory import DIRECTORY, LOCK, Sources
from scaleway_compatibility import aws_model, cockpit_rows, messaging_rows, registry_rows, require, s3_rows
from scaleway_inventory import load_json
from scaleway_protocol_sources import DOC_REV, MODEL_REV, PROVIDER, STANDARDS, URLS, VERSIONS
from scaleway_source_fetch import InventoryError, MAX_SOURCE

PROTOCOLS = DIRECTORY / "protocols"
FILENAME = "inventory.json"
EVIDENCE = {
    "signature": ["AWS Signature Version 4", "/s3/aws4_request"],
    "queue-endpoint": ["sqs.mnq.fr-par.scaleway.com", "aws_access_key_id"],
    "topic-endpoint": ["sns.mnq.fr-par.scaleway.com", "aws_access_key_id"],
    "registry": ["docker login", "rg.fr-par.scw.cloud", "--password-stdin"],
    "push": ["docker push"], "pull": ["pull the image with Docker", "pulls/min"],
    "ai": ["not supported", "/v1/completions", "/v1/chat/completions", "/v1/embeddings"],
    "models": ["api.scaleway.ai/v1/models", "Authorization: Bearer"],
    "audio": ["transcriptions"], "batches": ["batches"],
    "audit": ["Audit Trail"], "otlp": ["OTLP/HTTP"],
    "loki": ["/loki/api/v1/push"], "mimir": ["/api/v1/push"], "tempo": ["/api/traces/"],
    "prometheus": ["/api/v1/query"], "alertmanager": ["alerts"],
}


def projection(content: dict[str, bytes], control: dict) -> dict:
    require(content.keys() == URLS.keys(), "missing or unexpected compatibility source")
    for name in EVIDENCE:
        for token in EVIDENCE[name]:
            require(token.encode() in content[name], f"{name}: missing evidence for {token}")
    decoded = {key: raw.decode("utf-8") for key, raw in content.items()}
    for key in PROVIDER:
        require(decoded[key].startswith("---") and "title:" in decoded[key][:512], f"incomplete MDX: {key}")
    models = {key: aws_model(key, content["aws-" + key]) for key in VERSIONS}
    generative = [row for row in control["entries"] if row["route"] == "/api/generative-apis"]
    require(len(generative) == 1, "missing or duplicate Generative APIs contract")
    schema = generative[0]
    ai = [{"method": row["method"], "path": row["path"], "operation_id": row["operation_id"],
           "owner": 73 if "/audio/" in row["path"] or "/batches" in row["path"] else 72}
          for row in schema["operations"]]
    require(all(row["path"] != "/v1/completions" and not row["path"].endswith("/v1/completions")
                for row in ai), "AI schema contradicts provider compatibility policy")
    require({"models", "responses", "embeddings", "transcriptions", "batches", "completions", "rerank"}
            <= {row["path"].split("/")[-1] for row in ai}, "AI endpoint coverage changed")
    ai_record, = (r for r in control["sources"] if r["url"] == schema["schema_url"])
    return {
        "s3": {"auth": "s3-sigv4", "authority": "s3.{region}.scw.cloud",
               "actions": s3_rows(decoded["s3"], models["s3"])},
        **{key: {"auth": key + "-sigv4", "authority": key + ".mnq.{region}.scaleway.com",
                 **messaging_rows(key, decoded[key], models[key])} for key in ("sqs", "sns")},
        "cockpit": {"auth": "cockpit-token", "endpoints": cockpit_rows(decoded["cockpit"])},
        "registry": {"auth": "registry-login", "authority": "rg.{region}.scw.cloud",
                     "endpoints": registry_rows(decoded["oci"])},
        "generative": {"auth": "bearer", "authority": "api.scaleway.ai", "schema": ai_record,
                       "operations": ai, "stream_owner": 74, "unsupported": ["/v1/completions"]},
    }


def observe(sources: Sources, records: list | None = None) -> dict:
    if records is not None:
        require([row["url"] for row in records] == list(URLS.values()), "source order or membership changed")
    content = {name: sources.get(url, records[i] if records is not None else None)
               for i, (name, url) in enumerate(URLS.items())}
    return dict(format=1, docs_revision=DOC_REV, aws_revision=MODEL_REV,
                standard_keys=list(STANDARDS), aws_versions=VERSIONS,
                sources=sources.records, products=projection(content, load_json(LOCK.read_bytes())))


def verify(directory: Path = PROTOCOLS, *, capture: bool = False, live: bool = False) -> dict:
    path = directory / FILENAME
    if capture:
        require(not directory.exists(), "capture requires a new directory")
        result = observe(Sources(directory, capture=True))
        result["observed_at"] = datetime.now(timezone.utc).isoformat()
        with path.open("x", encoding="ascii") as output:
            json.dump(result, output, indent=2)
            output.write("\n")
    else:
        require(path.stat().st_size <= MAX_SOURCE, "oversized protocol inventory")
        locked = load_json(path.read_bytes())
        result = observe(Sources(directory, live=live), locked["sources"])
        result["observed_at"] = locked["observed_at"]
        require(result == locked, "protocol lock differs from reconstructed evidence")
    return result


def main() -> int:
    cli = argparse.ArgumentParser(description=__doc__)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--capture", type=Path, help="write candidate to a new directory")
    mode.add_argument("--fetch", action="store_true", help="compare pinned public documents over HTTPS")
    args = cli.parse_args()
    try:
        lock = verify(args.capture or PROTOCOLS, capture=args.capture is not None, live=args.fetch)
        print(f"Scaleway protocols: {len(lock['sources'])} pinned sources, "
              f"{len(lock['products'])} compatibility inventories verified")
    except (OSError, ValueError, KeyError, TypeError, IndexError, RecursionError) as error:
        print(f"Scaleway protocols: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
