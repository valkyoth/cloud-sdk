#!/usr/bin/env python3
"""Reconcile locked Scaleway control fields with callable generated declarations offline."""
from __future__ import annotations

import argparse
from collections import Counter
import os
import subprocess
import sys

import generate_scaleway_control as cat
from provider_drift_model import read_bounded_bytes
from scaleway_catalog.decisions import REQUIRED
from scaleway_catalog.schema import snake
from scaleway_compatibility import require
from scaleway_field_graph import canonical, fingerprint
from scaleway_inventory import ROOT, load_json
from scaleway_ownership import operation_key
from scaleway_projection_fields import Fields
from scaleway_projection_graph import bind
from scaleway_projection_nulls import DECISIONS, GRAPHS, review
from scaleway_projection_operations import audit, original
import scaleway_projection_rust as rust
from scaleway_supplement_types import enriched

AUTHORITY = "api.scaleway.com"
# Pin the complete sets of (operation, logical address, origin) separately
# from the six explicit decisions, not merely aggregate restriction counts.
LOCAL_PRESENCE = "862c1f8797e45960c8ab9aa8954f0e0b30d80403c6cf5e134182009806beb92b"
LOCAL_NULL = "68ab26954254ac9fc969f37bcdf3d322bb0ef6597d9e81b0f5435d98e17176d3"


def same(label: str, expected, actual) -> None:
    expected, actual = set(expected), set(actual)
    require(expected == actual, f"{label}: missing {sorted(expected - actual)[:3]}, "
            f"unexpected {sorted(actual - expected)[:3]}")


def read_ledger() -> dict:
    entries = {}
    for line in read_bounded_bytes(cat.LEDGER, "Scaleway ledger", 8 << 20).splitlines():
        row = load_json(line)
        key = row["id"]
        require(key not in entries, f"duplicate ledger identity {key}")
        entries[key] = row
    return entries


def admitted(ledger: dict) -> set[str]:
    enabled = set()
    for key, row in ledger.items():
        if row["authority"] != AUTHORITY:
            continue
        require(bool(row["owner"]) == (row["disposition"] == "supported"),
                f"{key}: owner and disposition disagree")
        if row["owner"]:
            enabled.add(key)
    require(len(enabled) == 1591, "control denominator changed: review C76")
    require(set(REQUIRED) <= enabled, "unadmitted operation in body decisions")
    return enabled


def declarations(projects: dict, ledger: dict) -> dict:
    indexed = {}
    for path, block in projects.items():
        require(block.calls, f"model-only interface {path}")
        for call in block.calls:
            key = call.wire["id"]
            require(key not in indexed and call.wire == ledger.get(key), f"duplicate or stale call: {key}")
            indexed[key] = path, call
    same("declared control operations", admitted(ledger), indexed)
    return indexed


def sources():
    """No ACTIVE cutoff here: an omitted projection must fail, even an entire family."""
    control = load_json(read_bounded_bytes(cat.LOCK, "Scaleway inventory", 8 << 20))
    for entry, source in cat.schemas(control):
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            continue
        mapped = enriched(entry, source)
        require(original(mapped) == source, f'{entry["schema_url"]}: type bridge lost source fields')
        yield entry, source, mapped


def narrowed(label: str, rows: list, pinned: str) -> None:
    digest = fingerprint(sorted(rows))
    require(digest == pinned, f"new or stale {label} decisions: review {len(rows)} positions ({digest})")


def local_decisions(fields: Fields) -> tuple[list, list]:
    """Audit the policy itself even when the projector and witness share a new decision."""
    presence = [[fields.key, addr, fact["presence"]] for addr, fact in fields.rows.items()
                if fact.get("presence") not in {None, "optional", "schema"}]
    nulls = [[fields.key, addr, reason] for addr, reason in fields.limits.items()
             if (fields.key, addr) not in DECISIONS]
    return presence, nulls


def walk(projects: dict, ledger: dict, show: str | None = None) -> dict:
    calls = declarations(projects, ledger)
    counts = Counter(interfaces=len(projects))
    seen, routes, ids = set(), set(), set()
    reached = {path: set() for path in projects}
    restrictions, decisions = {}, {}
    presence, nulls = [], []
    report = {}
    for entry, source, mapped in sources():
        counts["schemas"] += 1
        path = (entry["family"], entry["version"], snake(entry["interface"].removesuffix("Api") or "api"))
        for row in entry["operations"]:
            key = operation_key(entry, row)
            route = row["method"], row["path"]
            require(key not in seen and route not in routes and snake(key) not in ids,
                    f"duplicate source operation, route or local ID {key}")
            seen.add(key)
            routes.add(route)
            ids.add(snake(key))
            require(key in calls and calls[key][0] == path, f"missing or misplaced call: {key}")
            call = calls[key][1]
            fields, detail = audit(entry, mapped, row, call, projects[path].models, source)
            bind(fields, source, detail)
            if evidence := review(fields, entry, source, row):
                decisions[key] = evidence
            required, narrower = local_decisions(fields)
            presence.extend(required)
            nulls.extend(narrower)
            reached[path].update(fields.visited)
            counts.update(fields.counts)
            if fields.limits:
                restrictions[key] = fields.limits
            if key == show:
                report = dict(detail, module="::".join(path), source=entry["schema_url"],
                              progress=call.wire["progress"], effect=call.risk)
    same("source identities", seen, calls)
    for path, block in projects.items():
        same(f"reachable models {'::'.join(path)}", reached[path], block.models)
        counts["models"] += len(block.models)
        counts["declarations"] += sum(len(model.fields) for model in block.models.values())
    same("required nullable operations", GRAPHS, decisions)
    same("required nullable positions", DECISIONS,
         ((key, addr) for key, rows in decisions.items() for addr in rows))
    narrowed("local presence", presence, LOCAL_PRESENCE)
    narrowed("local null", nulls, LOCAL_NULL)
    require(show is None or report, f"unknown control operation: {show}")
    return dict(counts=dict(sorted(counts.items())), restrictions=restrictions, detail=report,
                decisions=decisions)


def verify(show: str | None = None) -> dict:
    os.environ["CARGO_NET_OFFLINE"] = "true"
    cat.build_parser()
    ledger = read_ledger()
    projects = cat.projects(ledger)
    result = walk(projects, ledger, show)
    files = cat.render(projects)
    cat.reconcile(cat.TARGET, files)
    rust.verify(projects, files)
    helper = cat.TARGET.parent / "intent/vpc/traffic.rs"
    rust.compare(rust.tool(), "VPC ACL null constructor", "",
                 read_bounded_bytes(helper, "ACL helper", 128 << 10), mode="acl-helper")
    return result


BASELINE = {
    "Supported control operations / source schemas / Rust interfaces":
        "operations schemas interfaces",
    "Experimental / deprecated / paginated operations":
        "experimental deprecated paginated",
    "Original wire positions":
        "graph.positions",
    "Parameters / properties / collection element positions":
        "graph.parameters graph.properties graph.elements",
    "Generated models / field declarations (including one raw input)":
        "models declarations",
    "Logical member uses (excluding locality and raw bytes)":
        "members",
    "Typed path / query / JSON input / JSON output members":
        "members.request.Path members.request.Query members.request.Body members.response.Body",
    "Region / zone substitutions via locality policy":
        "locality.region locality.zone",
    "Collection element uses / recursive back edges":
        "elements back_edges",
    "Nullable member / nullable element uses":
        "nullable_members nullable_elements",
    "Exactly-one / at-most-one group uses":
        "choices.mandatory choices.exclusive",
    "Repeated / CSV query fields":
        "repeated_queries kind.Csv",
}


def check_baseline(text: str, counts: dict) -> None:
    """Keep the published totals tied to the same walk as the release gate."""
    header = "| Measure | Count |\n| --- | ---: |\n"
    require(text.count(header) == 1, "expected one Scaleway projection baseline")
    rows = text.split(header)[1].split("\n\n", 1)[0].splitlines()
    require(len(rows) == len(BASELINE), "incomplete or additional projection measures")
    for label, keys in BASELINE.items():
        numbers = " / ".join(f"{counts[key]:,}" for key in keys.split())
        require(f"| {label} | {numbers} |" in rows,
                f"stale SCALEWAY_PROJECTIONS.md: {label} should report {numbers}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--show", metavar="ID", help="JSON field and representation evidence for one operation")
    output.add_argument("--json", action="store_const", const="counts", dest="output",
                        help="JSON counts for the active locked catalog")
    output.add_argument("--restrictions", action="store_const", const="restrictions", dest="output",
                        help="JSON addresses with narrower null support")
    output.add_argument("--null-decisions", "--strict-null", action="store_const", const="decisions",
                        dest="output", help="JSON required-null decisions (verification is always strict)")
    args = parser.parse_args()
    try:
        report = verify(args.show)
        counts = report["counts"]
        if args.show or args.output:
            key = "detail" if args.show else args.output
            sys.stdout.buffer.write(canonical(report[key]) + b"\n")
        else:
            baseline = ROOT / "docs/SCALEWAY_PROJECTIONS.md"
            check_baseline(baseline.read_text(encoding="utf-8"), counts)
            print(f"Scaleway control: {counts['operations']} operations, {counts['graph.positions']} "
                  f"source positions, {counts['models']} models, "
                  f"{counts['declarations']} field declarations, {counts['members']} member uses, "
                  f"{counts['elements']} collection elements, {counts['localities']} localities.")
            print("Required nullable inputs (see --null-decisions): " + ", ".join(
                f"{n} {name.removeprefix('required_nullable.')}"
                for name, n in counts.items() if name.startswith("required_nullable.")))
            print("Narrower explicit null support (see --restrictions): " + ", ".join(
                f"{n} {name.removeprefix('restriction.')}"
                for name, n in counts.items() if name.startswith("restriction.")))
        return 0
    except (OSError, ValueError, TypeError, KeyError, AttributeError, IndexError, RecursionError,
            subprocess.SubprocessError) as error:
        print(f"Scaleway control projections: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
