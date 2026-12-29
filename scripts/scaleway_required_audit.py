#!/usr/bin/env python3
"""Replay the reviewed control-plane body requirements from local, pinned sources."""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import tarfile

import check_scaleway_coverage as c3
from provider_drift_model import canonical_sha256
import scaleway_clients as clients
from scaleway_compatibility import require
from scaleway_control_wire import body_groups
from scaleway_inventory import load_json
from scaleway_ownership import operation_key
from scaleway_pagination import deref
import scaleway_required as review
from scaleway_required_review import ADD, CANDIDATES, PROSE, SDK_ONLY
from scaleway_required_sdk import Evidence
import scaleway_sdk_surface as go
from scaleway_source_fetch import InventoryError
from scaleway_supplement_types import enriched


def sample_keys(op: dict) -> set[str]:
    """Read the exact JSON portion only. Never invoke a shell or interpolate sample text."""
    samples = [s["source"] for s in op["x-codeSamples"] if s["lang"] == "cURL"]
    require(len(samples) == 1 and len(samples[0]) <= 16384, "unreviewed generated sample")
    parts = samples[0].split(" -d ")
    require(len(parts) == 2 and parts[1].startswith("'{"), "unrecognized sample body")
    obj, end = json.JSONDecoder().raw_decode(parts[1], 1)
    require(isinstance(obj, dict) and parts[1][end:end + 1] == "'", "invalid sample delimiter")
    return set(obj)


def _other(prop: dict, evidence: dict) -> str:
    """Explain a non-promotion. These defaults can never be used to add a field."""
    if not evidence:
        return "no-sdk"
    if evidence["choice"]:
        return "choice"
    if prop.get("deprecated"):
        return "deprecated"
    if evidence["profile"] or evidence["generated"] or evidence["go_default"]:
        return "client-default"
    if "default" in prop:
        return "schema-default"
    if evidence["go_type"].startswith(("[]", "map[")):
        return "collection"
    return "no-affirmative-evidence"


def _check_addition(key: str, name: str, reason: str, sdk: dict) -> None:
    address = f"{key}.{name}"
    require(reason in ADD and not sdk.get("choice") and not sdk.get("private"),
            f"unsupported addition: {address}")
    if reason in {"operand", "stated", "target"}:
        require(sdk["python_required"] and not sdk["go_default"] and not sdk["go_type"].startswith("*")
                and sdk["omit_empty"] == (reason == "target"), f"changed SDK operand: {address}")
    if reason == "profile":
        require(sdk["profile"] and sdk["go_default"], f"changed client profile: {address}")
    if reason == "generated":
        require(sdk["generated"] and sdk["go_default"], f"changed generated name: {address}")


def inspect(entry: dict, schema: dict, projected: dict, row: dict, evidence: Evidence) -> dict:
    """Check all ordinary and exceptional field verdicts for one admitted operation."""
    key = operation_key(entry, row)
    method, path = row["method"], row["path"]
    op = schema["paths"][path][method.lower()]
    other = projected["paths"][path][method.lower()]
    node = review.body(schema, op)
    props, declared = node.get("properties", {}), set(node.get("required", []))
    require(declared <= props.keys(), f"absent declared property: {key}")
    additions = review.required_fields(entry, schema, row, op)
    require(additions == review.required_fields(entry, projected, row, other),
            f"presence differs after enrichment: {key}")
    replay = evidence.inspect(key, row, node)
    sdk = replay.pop("fields")
    extra = sdk.keys() - props.keys()
    require(extra == SDK_ONLY.get(key, set()), f"changed non-catalog SDK fields: {key}")
    candidates = {k for k in props if k not in declared and sdk.get(k, {}).get("python_required")}
    require(candidates == CANDIDATES.get(key, {}).keys(), f"unreviewed SDK candidate: {key}")
    experimental = entry.get("experimental", False)
    sample = sample_keys(op) if props and not experimental else None
    if sample is not None:
        require(candidates | declared <= sample <= props.keys(), f"generated sample drift: {key}")
    reviewed = review._review(key, schema, node)
    fields = {}
    for name in sorted(props):
        field, proof = props[name], sdk.get(name, {})
        direct = deref(schema, field) | field
        if name in declared:
            reason, decision = "schema-required", "declared"
        else:
            reason = reviewed.get(name) or _other(direct, proof)
            decision = "add" if name in additions else "hold"
            if decision == "add":
                _check_addition(key, name, reason, proof)
        kinds = direct.get("type")
        nullable = bool(direct.get("nullable") or isinstance(kinds, list) and "null" in kinds)
        fields[name] = dict(decision=decision, reason=reason, default="default" in direct, nullable=nullable,
                            sample=name in sample if sample is not None else None, **proof)
    kind = ("json" if props else "empty-json" if node else "raw" if "requestBody" in op else "absent")
    return dict(id=key, method=method, path=path, source=entry["schema_url"],
                experimental=experimental, body=kind, groups=body_groups(node),
                declared=sorted(declared), additional=sorted(additions), sdk_only=sorted(extra),
                fields=fields, **replay)


def collect(archive: Path | None = None) -> list[dict]:
    """Reconstruct the ledger with no network or optional SDK runtime."""
    control = load_json(c3.LOCK.read_bytes())
    evidence = Evidence(control, archive)
    rows, seen = {}, set()
    for entry, schema in c3.schemas(control):
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            continue
        label = review.label(entry)
        require(label not in seen, f"duplicate presence review: {label}")
        seen.add(label)
        projected = enriched(entry, schema)
        observed = {review.source_digest(entry, doc) for doc in (schema, projected)}
        require(observed == review.DOCUMENTS.get(label), f"request sources changed: {label}")
        for row in entry["operations"]:
            record = inspect(entry, schema, projected, row, evidence)
            key = record["id"]
            require(key not in rows, f"duplicate presence row: {key}")
            rows[key] = record
    require(seen == review.DOCUMENTS.keys(), "missing or extra reviewed document")
    require((CANDIDATES.keys() | PROSE.keys() | SDK_ONLY.keys()) <= rows.keys(), "stale presence review")
    return [rows[k] for k in sorted(rows)]


def summarize(rows: list[dict]) -> dict:
    """Report exact coverage and source-bound decision counts, not a support claim."""
    reasons = Counter()
    fields = [f for row in rows for f in row["fields"].values()]
    for field in fields:
        reasons[field["reason"]] += 1
    return dict(
        operations=len(rows), experimental=sum(row["experimental"] for row in rows),
        bodies=dict(Counter(row["body"] for row in rows)), fields=len(fields),
        declared=sum(len(row["declared"]) for row in rows),
        affected=sum(bool(row["additional"]) for row in rows),
        first_required=sum(bool(row["additional"]) and not row["declared"] for row in rows),
        additional=sum(len(row["additional"]) for row in rows),
        nullable_required=sum(f["nullable"] and f["decision"] != "hold" for f in fields),
        python_candidates=sum(f.get("python_required", False) and f["decision"] != "declared" for f in fields),
        sdk_only=sum(len(row["sdk_only"]) for row in rows),
        reasons=dict(reasons),
    )


def binding(rows: list[dict]) -> str:
    """Bind the full field ledger plus SDK identities, not just its aggregate counts."""
    return canonical_sha256([go.REVISION, clients.PINS, clients.INDEX_SHA, rows])


REVIEWED = "f86a1dccd6266194f53fbf7634f123cbc0ca8a45b0774d3a47e05a597983daec"


def verify(archive: Path | None = None) -> list[dict]:
    """Fail closed on any difference from the reviewed field-level evidence."""
    records = collect(archive)
    require(binding(records) == REVIEWED, "Scaleway body evidence changed; independent review required")
    return records


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--show", metavar="ID", help="show the exact body decision for one ledger ID")
    mode.add_argument("--json-lines", action="store_true", help="print one JSON record per control operation")
    parser.add_argument("--typescript-archive", type=Path, help="also check local pinned TS type declarations")
    args = parser.parse_args()
    c3.build_parser()
    rows = verify(args.typescript_archive)
    if args.show is not None:
        selected = [r for r in rows if r["id"] == args.show]
        require(len(selected) == 1, "unknown control operation")
        print(json.dumps(selected[0], indent=2, sort_keys=True))
    elif args.json_lines:
        for record in rows:
            print(json.dumps(record, sort_keys=True, separators=(",", ":")))
    else:
        print(json.dumps(summarize(rows) | dict(sha256=REVIEWED,
                         typescript_replayed=args.typescript_archive is not None), sort_keys=True))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, EOFError, ValueError, KeyError, TypeError, InventoryError,
            subprocess.CalledProcessError, tarfile.TarError) as error:
        sys.exit(f"Scaleway body review failed: {error}")
