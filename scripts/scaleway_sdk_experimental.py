#!/usr/bin/env python3
"""Offline C3 projection of reviewed experimental customer routes from the pinned SDKs."""

from __future__ import annotations

import argparse
import ast
from collections import Counter, defaultdict
from dataclasses import asdict
from itertools import islice
from pathlib import Path
import subprocess
import sys
import zlib

from provider_drift_model import canonical_bytes, canonical_sha256
from scaleway_clients import PINS
from scaleway_inventory import check_references, load_json, operations
import scaleway_sdk_ast as py
from scaleway_sdk_review import Review, decisions
import scaleway_sdk_surface as go
from scaleway_sdk_surface import key, require
from scaleway_sdk_wire import Models, bindings
from scaleway_source_fetch import InventoryError

DIRECTORY = Path(__file__).resolve().parents[1] / "provider-drift/scaleway"
EVIDENCE = DIRECTORY / "experimental"
CONTROL = "f40d93cc003fa63ab92d45a9614e6a3ab034c58b45c56b0b3d064f1e6e77332f"
GO_LINK = f"https://github.com/scaleway/scaleway-sdk-go/blob/{go.REVISION}/"
PY_LINK = f"https://github.com/scaleway/scaleway-sdk-python/blob/{py.PYTHON}/"
# These runtime bridge files were reviewed separately in the pinned Python tarball.
BRIDGES = {
    "money": "8ab521674de3ec2bc3db2a8d4c67621a4de8dfd553dbe859ed07d31054e1fd63",
    "scwfile": "3eaef0aa27475ecbf734bb468fbb3b9732788cd3f4c60033d04ab36153209a2d",
    "serviceinfo": "5fd08a56f9077feb2bd1c1245ce6e56718140e0a20e034adae39d6ea2e1968a4",
}


def audience(row: dict, call: py.Call, review: Review) -> None:
    """Check explicit contrary visibility signals before any schema can reach C3."""
    name = row["operation_id"]
    doc = ast.get_docstring(call.function) or ""
    if not name[0].isupper() or call.function.name.startswith("_"):
        require(review.owner is None and review.code == "unexported", "unexported customer operation")
    if "for the console" in doc:
        require(review.owner is None and review.code == "console-only", "console operation in scope")
    if "Console" in name:
        require(review.owner is None and review.code == "domain-console", "console search in scope")
    if "not intended to be called by end users" in doc:
        require(review.owner is None and review.code == "node-installer", "installer operation in scope")
    if py.annotation(call.function.returns) == "ServiceInfo":
        require(review.owner is None and review.code == "debug-only", "diagnostic API in scope")
    require(review.deprecated == (":deprecated" in doc), "deprecation status changed")
    if review.owner is not None:
        require(14 <= review.owner <= 74 and "WebAuthn" not in name and name != "CreateJWT",
                "unreviewed audience or owner")


def identity(package: str, receiver: str) -> tuple[str, str, str]:
    family, version = package.split("/")
    require(receiver.endswith("API"), "unrecognized SDK interface")
    return "secret_manager" if family == "secret" else family, version, receiver[:-3] + "Api"


def pair(file: str, package: str, receiver: str, models: Models, paths: dict, owners: dict) -> tuple[dict, dict]:
    """Build exactly one family/version/interface entry for the existing C3 schema loop."""
    family, version, interface = identity(package, receiver)
    url = go.RAW + file
    title = f"{family} {interface} (experimental SDK projection)"
    scheme = {"type": "apiKey", "in": "header", "name": "X-Auth-Token"}
    schema = {"openapi": "3.1.0", "info": {"title": title, "version": version},
              "servers": [{"url": "https://api.scaleway.com"}], "paths": paths,
              "components": {"schemas": models.complete(), "securitySchemes": {"scaleway": scheme}},
              "x-source": url, "x-python-source": PY_LINK + py.ROOT + package + "/api.py"}
    check_references(schema)
    entry = dict(family=family, version=version, interface=interface, schema_url=url, schema_title=title,
                 disposition="supported", experimental=True, reason="SDK evidence only; no direct HTTP support claim")
    rows = operations(entry, schema, allow_unassigned=True)
    require(set(owners) == {op["operation_id"] for op in rows}, "unassigned experimental operation")
    entry["operations"] = [op | dict(owner_candidates=[owners[op["operation_id"]]]) for op in rows]
    return entry, schema


def project_file(file: str, text: str, rows: list, remaining: dict, index: dict) -> list:
    """Match only the non-catalog, non-Artifact and non-regional-LB remainder by HTTP shape."""
    package = "/".join(file.split("/")[1:3])
    client = py.Client(package)
    bodies = {key(r): body for r, body in go.requests(text)}
    grouped = defaultdict(list)
    for row in rows:
        grouped[row["receiver"]].append(row)
    result = []
    for receiver, selected in sorted(grouped.items()):
        models = Models(package, text, client)
        paths, owners = {}, {}
        for row in selected:
            name, method = row["operation_id"], row["method"]
            spec = remaining.pop((package, receiver, name), None)
            require(spec and spec[1] == method, "unknown or changed experimental operation: " + name)
            review = spec[0]
            call = client.calls.get(key(row))
            require(call is not None and py.simple(call.function.name) == py.simple(name), "no Python match: " + name)
            audience(row, call, review)
            operation_id = "/".join((*identity(package, receiver), name))
            require(operation_id not in index["routes"], "duplicate supplemental contract")
            index["routes"][operation_id] = dict(
                method=method, path=call.path, owner=review.owner, review=review.code,
                status="experimental" if review.owner is not None else "excluded", deprecated=review.deprecated,
                go=GO_LINK + file + "#L" + str(row["line"]),
                python=PY_LINK + py.ROOT + package + "/api.py#L" + str(call.function.lineno),
                python_method=call.receiver + "." + call.function.name)
            require(index["reviews"].setdefault(review.code, asdict(review)) == asdict(review), "ambiguous review")
            if review.owner is None:
                continue
            operation = bindings(models, row, bodies[key(row)], call)
            operation.update({"x-review": review.code, "x-preconditions": review.constraint})
            paths.setdefault(call.path, {})[method.lower()] = operation
            owners[name] = review.owner
        if paths:
            result.append(pair(file, package, receiver, models, paths, owners))
    return result


def derive(control: dict, directory: Path, sdk: Path) -> tuple[list, dict]:
    """Recompute all decisions from verified archives, never from generated supplements."""
    require(canonical_sha256(control) == CONTROL, "expected raw December control inventory; re-review changes")
    files, historical = go.sources(control, directory, sdk)
    report = go.compare(control, files, historical)
    prior = load_json(go.read(sdk / "routes.json"))
    require(all(report[k] == prior[k] for k in report), "stale Go route comparison")
    index = dict(format=1, control_sha256=report["control_sha256"], go_revision=go.REVISION,
                 python_revision=py.PYTHON, python_archive_sha256=PINS["python"][1],
                 bridge_sha256=BRIDGES, reviews={}, routes={}, schemas={})
    pending, pairs = decisions(), []
    for file, group in report["files"].items():
        rows = [r for r in group["routes"] if r["scope"] == "unresolved"]
        if rows:
            pairs.extend(project_file(file, files[file], rows, pending, index))
    require(not pending, "SDK review contains stale operations")
    counts = Counter(row["status"] for row in index["routes"].values())
    require(counts == {"experimental": 122, "excluded": 15}, "experimental review totals changed")
    index["counts"] = dict(counts)
    for entry, schema in pairs:
        filename = ".".join(entry[k] for k in ("family", "version", "interface")) + ".openapi.json"
        require(filename not in index["schemas"], "duplicate supplemental schema")
        index["schemas"][filename] = dict(entry=entry, schema_sha256=canonical_sha256(schema))
    return pairs, index


def render(index: dict) -> bytes:
    """Generate an auditable decision table from the same constrained rows as C3."""
    lines = ["# Experimental SDK Review", "",
             "Generated from the 2026-12-28 control lock. Experimental means SDK corroboration only,",
             "not official direct HTTP support, current availability or permission to execute.",
             "Owner is the proposed implementation checkpoint. Exclusions have no schema or owner.", "",
             "| Contract ID | Verb and path | Status | Owner | Review | Evidence |",
             "| --- | --- | --- | ---: | --- | --- |"]
    for name, row in sorted(index["routes"].items()):
        status = row["status"] + (", deprecated" if row["deprecated"] else "")
        lines.append(f"| `{name}` | `{row['method']} {row['path']}` | {status} | {row['owner'] or '-'} | "
                     f"`{row['review']}` | [Go]({row['go']}) [Python]({row['python']}) |")
    lines += ["", "## Preconditions and exclusions", "",
              "Product guides and release notes are context, not grants for individual routes.", "",
              "| Review | Boundary |", "| --- | --- |"]
    for code, rule in sorted(index["reviews"].items()):
        link = f" [Context]({rule['reference']})" if rule["reference"] else ""
        lines.append(f"| `{code}` | {rule['constraint']}{link} |")
    return ("\n".join(lines) + "\n").encode("ascii")


def outputs(pairs: list, index: dict) -> dict:
    data = {"review.md": render(index), "index.json": canonical_bytes(index) + b"\n"}
    for path, (entry, schema) in zip(index["schemas"], pairs, strict=True):
        require(index["schemas"][path]["entry"] == entry, "schema order mismatch")
        data[path] = canonical_bytes(schema) + b"\n"
    return data


def experimental_schemas(control: dict, directory: Path = DIRECTORY, sdk: Path = go.SDK,
                         evidence: Path = EVIDENCE) -> list:
    """C3 hook: verify every derived byte before returning any experimental schema."""
    pairs, index = derive(control, directory, sdk)
    data = outputs(pairs, index)
    require(not evidence.is_symlink() and {p.name for p in islice(evidence.iterdir(), len(data) + 1)}
            == data.keys(), "experimental bundle membership changed")
    for path, expected in data.items():
        require(go.read(evidence / path) == expected, "experimental evidence changed: " + path)
    return pairs


def regenerate(control: dict, directory: Path, sdk: Path, destination: Path) -> list:
    """Emit a new candidate from the existing C1, Go and client archives without network access."""
    require(not destination.exists() and not destination.is_symlink(), "new directory required")
    pairs, index = derive(control, directory, sdk)
    data = outputs(pairs, index)
    destination.mkdir()
    for path, content in data.items():
        go.write(destination / path, content)
    return pairs


def main() -> int:
    cli = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    cli.add_argument("--control", type=Path, default=DIRECTORY)
    cli.add_argument("--sdk", type=Path, default=go.SDK)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--evidence", type=Path, default=EVIDENCE)
    mode.add_argument("--regenerate", type=Path, metavar="NEW_DIR")
    args = cli.parse_args()
    try:
        control = load_json(go.read(args.control / "inventory.json"))
        if args.regenerate:
            pairs = regenerate(control, args.control, args.sdk, args.regenerate)
        else:
            pairs = experimental_schemas(control, args.control, args.sdk, args.evidence)
        count = sum(len(entry["operations"]) for entry, _ in pairs)
        print(f"Scaleway SDK-only remainder: {count} experimental contracts in {len(pairs)} schemas; "
              f"{len(decisions()) - count} excluded. No direct HTTP support inferred.")
    except (OSError, EOFError, ValueError, TypeError, KeyError, IndexError, RecursionError,
            zlib.error, subprocess.SubprocessError) as error:
        print(f"Scaleway experimental SDK evidence: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
