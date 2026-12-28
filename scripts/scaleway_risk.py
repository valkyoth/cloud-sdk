#!/usr/bin/env python3
"""Check reviewed Scaleway control and AI operation effects offline; never grant approval."""

from __future__ import annotations

import argparse
from collections import Counter
from functools import lru_cache
import hashlib
from pathlib import Path
import re
import subprocess
import sys

from provider_drift_model import read_bounded_bytes
from scaleway_compatibility import require
from scaleway_field_graph import canonical, fingerprint, operation_graph
from scaleway_inventory import METHODS, ROOT, load_json
from scaleway_ownership import operation_key, owner
from scaleway_path import validate_operation_path
from scaleway_source_fetch import InventoryError


DIRECTORY = ROOT / "provider-drift/scaleway/risks"
EFFECT_FIELDS = ("risk", "sensitive_read", "precondition", "retry", "reason")
SOURCE_FIELDS = ("id", "method", "path", "owner", "experimental", "source_sha256")
IDENTITY = re.compile(r"[a-z][a-z0-9_]*/v[0-9]+(?:(?:alpha|beta)[0-9]+)?/[a-zA-Z0-9_]+/[a-zA-Z][a-zA-Z0-9_]*")


def evidence(entry: dict, schema: dict, row: dict, op: dict) -> dict:
    """Identify a reviewed C3 input, independently of any effect decision."""
    require(entry.get("disposition") == "supported", "risk requires a supported operation")
    key = operation_key(entry, row)
    require(IDENTITY.fullmatch(key) and row in entry["operations"], "unknown operation row")
    path, method = row["path"], row["method"]
    item = schema["paths"][path]
    actual = item[method.lower()]
    require(isinstance(op, dict) and op.get("operationId") == row["operation_id"]
            and (op is actual or canonical(op) == canonical(actual)), f"wrong operation body: {key}")
    header = {k: entry[k] for k in ("family", "version", "interface", "schema_url",
              "disposition", "experimental", "visibility") if k in entry}
    context = {k: v for k, v in schema.items() if k not in {"components", "paths"}}
    shared = {k: v for k, v in item.items() if k not in METHODS}
    graph = operation_graph(schema, path, method)
    # A GET can consume a secret. The expiry action lives in a policy component
    # not necessarily reachable from the access operation's response.
    policy = {}
    if entry["family"] == "secret_manager":
        policy = {k: v for k, v in schema["components"]["schemas"].items() if ".Ephemeral" in k}
    digest = fingerprint([header, context, shared, row, op, graph, policy])
    return dict(id=key, method=method, path=path, owner=owner(entry, row),
                experimental=entry.get("experimental", False), source_sha256=digest)


# Independent pins: a manifest edit is a review, not a side effect of refreshing C3.
PINS = {
    "account-containers.jsonl": (290,
        "82b1639f262c1c95979ebf2125530fbcc3be136129ab763e5c707c8a05da2778"),
    "data_orchestrator-functions.jsonl": (332,
        "7d97fbfdff6267a2aee85a772ebc6599358842d158288237559c716cd90b5338"),
    "generative_apis-instance.jsonl": (263,
        "333332d0841189a76d21ba55381d6cbf60205fbe3643df0d11a1f6b7d36afaac"),
    "interlink-mnq.jsonl": (271,
        "d5ab60dc586a4c9d974da2d458a114c619949f8fb630e8e856c118c9c06ad190"),
    "mongodb-secret_manager.jsonl": (246,
        "e573f323d55292bd6268429563164e7d220dd18a694371d24cc0c35fab681ebd"),
    "serverless_jobs-webhosting.jsonl": (200,
        "b2b200fbc5f995f7d23cf449fedab68c49115eea1e8444c86725713007e3def5"),
}

# Validation vocabulary, never a selector. A row must spell out all five fields.
REASONS = {
    "Read": {
        "inventory", "public-catalog", "personal-data", "identity-access-data",
        "credential-material", "financial-or-contract-data", "activity-or-diagnostics",
        "tenant-content", "protected-configuration",
    },
    "BillableRead": {"metered-protected-read"},
    "Mutation": {
        "create-or-annotate", "change-configuration", "attach-or-publish",
        "grant-or-enroll", "validation-or-query-command", "issue-or-reveal-credentials",
        "protected-processing", "restricted-validation", "restricted-create",
    },
    "BillableMutation": {
        "provision-or-order", "start-or-enable-charged-use", "expand-or-change-charges",
        "store-or-transfer", "metered-request", "run-or-schedule-work", "metered-key-operation",
    },
    "Destructive": {
        "remove-or-purge", "replace-or-overwrite", "interrupt-or-disable", "revoke-or-detach",
        "irreversible-transition", "rotate-or-revoke-credentials", "restore-or-reinstall", "terms-acceptance",
    },
    "BillableDestructive": {
        "binding-contract", "resize-or-replace", "commit-or-cancel-service",
        "restore-or-migrate", "irreversible-paid-change", "consume-expiring-secret",
        "power-or-terminate", "retention-or-expiry", "rotate-or-disable-version",
        "send-or-deliver", "change-spend-controls",
    },
}


def _validate(record: dict) -> None:
    require(isinstance(record, dict) and record.keys() == set(SOURCE_FIELDS + EFFECT_FIELDS),
            "missing or extra risk field")
    for field in ("experimental", "precondition", "sensitive_read"):
        require(type(record[field]) is bool, f"invalid risk boolean: {field}")
    for field in ("id", "method", "path", "source_sha256", "risk", "reason", "retry"):
        require(isinstance(record[field], str), f"invalid risk text: {field}")
    key, method, risk, reason = (record[k] for k in ("id", "method", "risk", "reason"))
    require(IDENTITY.fullmatch(key) and method in {"GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"},
            "invalid risk identity or method")
    validate_operation_path(record["path"])
    require(type(record["owner"]) is int and 14 <= record["owner"] <= 74, f"invalid owner: {key}")
    require(re.fullmatch("[a-f0-9]{64}", record["source_sha256"]), f"invalid risk source: {key}")
    require(risk in REASONS and reason in REASONS[risk], f"unreviewed risk or reason: {key}")
    require(record["retry"] == "Never", f"unreviewed retry: {key}")
    if risk.endswith("Read"):
        require(method in {"GET", "HEAD"} and not record["precondition"], f"invalid read: {key}")
        require(record["sensitive_read"] == (reason not in {"inventory", "public-catalog"}),
                f"invalid read sensitivity: {key}")
    if method == "DELETE":
        require(risk.endswith("Destructive"), f"unguarded deletion: {key}")
    if risk.endswith("Destructive") or reason in {
        "issue-or-reveal-credentials", "grant-or-enroll", "restricted-validation", "restricted-create",
    } or (risk == "BillableMutation" and reason != "metered-request"):
        require(record["precondition"], f"missing remote precondition: {key}")
    if key == "rdb/v1/Api/UpdateDatabaseBackup" or reason in {
        "consume-expiring-secret", "issue-or-reveal-credentials", "rotate-or-revoke-credentials",
        "rotate-or-disable-version", "protected-processing", "metered-key-operation", "metered-request",
    }:
        require(record["sensitive_read"], f"missing protected output guard: {key}")


def _read_manifest(directory: Path) -> dict[str, dict]:
    require(not directory.is_symlink() and directory.is_dir(), "missing or linked risk directory")
    for path in directory.iterdir():
        require(path.name in PINS, "unreviewed risk file")
    result = {}
    last = ""
    for name, (count, digest) in sorted(PINS.items()):
        raw = read_bounded_bytes(directory / name, name, 256 * 1024)
        require(hashlib.sha256(raw).hexdigest() == digest, f"risk file hash mismatch: {name}")
        require(raw.endswith(b"\n") and raw.count(b"\n") == count, f"risk file count: {name}")
        for line in raw[:-1].split(b"\n"):
            require(0 < len(line) <= 4096, f"invalid risk record length: {name}")
            record = load_json(line)
            _validate(record)
            require(line == canonical(record), f"noncanonical risk record: {name}")
            key = record["id"]
            require(last < key, f"duplicate or unordered risk record: {key}")
            last = key
            result[key] = record
    require(result, "empty risk manifest")
    return result


@lru_cache(maxsize=1)
def _manifest() -> dict[str, dict]:
    return _read_manifest(DIRECTORY)


def effect(entry: dict, schema: dict, row: dict, op: dict) -> dict:
    """Return a fresh decision for one exact supported operation, or fail closed."""
    key = operation_key(entry, row)
    record = _manifest().get(key)
    require(record is not None, f"missing risk review: {key}")
    actual = evidence(entry, schema, row, op)
    require(all(record[k] == actual[k] for k in SOURCE_FIELDS), f"stale risk review: {key}")
    return {k: record[k] for k in EFFECT_FIELDS}


def _supported():
    from check_scaleway_coverage import LOCK, schemas

    control = load_json(read_bounded_bytes(LOCK, "control inventory", 2 * 1024 * 1024))
    for entry, schema in schemas(control):
        if entry["disposition"] in {"unlisted-only", "private"}:
            continue
        require(entry["disposition"] == "supported", "unresolved Scaleway scope")
        for row in entry["operations"]:
            op = schema["paths"][row["path"]][row["method"].lower()]
            yield entry, schema, row, op


def verify() -> dict[str, dict]:
    """Check both directions of the source/manifest association, without updating either."""
    _manifest.cache_clear()
    reviewed = _manifest()
    checked, routes = {}, set()
    for entry, schema, row, op in _supported():
        key = operation_key(entry, row)
        require(key not in checked, f"duplicate risk operation: {key}")
        ai = entry["family"] == "generative_apis" and entry["interface"] == "OpenaiApi"
        route = ai, row["method"], row["path"]
        require(route not in routes, f"duplicate risk route: {key}")
        routes.add(route)
        decision = effect(entry, schema, row, op)
        checked[key] = {field: reviewed[key][field] for field in SOURCE_FIELDS} | decision
    missing = reviewed.keys() - checked.keys()
    if missing:
        raise InventoryError(f"{len(missing)} stale risk decisions, first: {min(missing)}")
    return checked


def inspect_source(key: str) -> dict:
    """Describe a source for manual review. This does not propose or approve an effect."""
    found = None
    for entry, schema, row, op in _supported():
        if operation_key(entry, row) == key:
            require(found is None, "duplicate operation to inspect")
            found = dict(source=evidence(entry, schema, row, op), url=entry["schema_url"],
                         summary=op.get("summary"), description=op.get("description"),
                         preconditions=op.get("x-preconditions"), deprecated=row["deprecated"])
    require(found is not None, "unknown or unsupported operation to inspect")
    return found


def main() -> int:
    from check_scaleway_inventory import build_parser

    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--show", metavar="ID", help="verify all, then show one reviewed record")
    mode.add_argument("--inspect-source", metavar="ID", help="source only, no decision or verification")
    args = parser.parse_args()
    try:
        build_parser()
        if args.inspect_source is not None:
            print(canonical(inspect_source(args.inspect_source)).decode("ascii"))
            return 0
        records = verify()
        if args.show is not None:
            require(args.show in records, "unknown risk operation")
            print(canonical(records[args.show]).decode("ascii"))
        else:
            counts = Counter(record["risk"] for record in records.values())
            print(f"Scaleway reviewed effects: {len(records)}, {dict(sorted(counts.items()))}")
            for field in ("experimental", "sensitive_read", "precondition"):
                print(f"{field}: {sum(r[field] for r in records.values())}")
    except (OSError, ValueError, TypeError, KeyError, AttributeError, IndexError,
            RecursionError, subprocess.SubprocessError) as error:
        print(f"Scaleway risks: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
