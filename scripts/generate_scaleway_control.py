#!/usr/bin/env python3
"""Build the typed control catalog offline; no fallback to arbitrary JSON or URLs."""

from __future__ import annotations

import argparse
from collections import defaultdict
from pathlib import Path, PurePosixPath
import subprocess
import sys

from check_scaleway_coverage import LEDGER, LOCK, MODES, build_parser, schemas
from scaleway_catalog.emit import render
from scaleway_catalog.project import Projection, module
from scaleway_compatibility import require
from scaleway_inventory import ROOT, load_json
from scaleway_ownership import operation_key
from scaleway_risk import effect
from scaleway_supplement_types import enriched

ACTIVE = 50
TARGET = ROOT / "crates/cloud-sdk-scaleway/src/control/api/generated"


def projects(ledger: dict) -> dict[tuple, Projection]:
    collected = defaultdict(list)
    for entry, schema in schemas(load_json(LOCK.read_bytes())):
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            continue
        mapped = None
        for row in entry["operations"]:
            wire = ledger[operation_key(entry,row)]
            if wire["authority"] != "api.scaleway.com" or wire["owner"] > ACTIVE:
                continue
            operation = schema["paths"][row["path"]][row["method"].lower()]
            require(wire["effect"] == effect(entry,schema,row,operation), "stale effect")
            if mapped is None:
                mapped = enriched(entry,schema)
            collected[module(entry)].append((entry,mapped,row,wire))
    return {path: Projection(sorted(group,key=lambda row:row[3]["owner"]))
            for path,group in collected.items()}


def reconcile(directory: Path, expected: dict[str,bytes], write: bool = False):
    require(not directory.is_symlink() and (directory.is_dir() or write and not directory.exists()),
            "invalid generated catalog directory")
    actual = set()
    for path in directory.rglob("*"):
        require(not path.is_symlink() and (path.is_dir() or path.is_file()), "irregular generated file")
        if path.is_file():
            actual.add(path.relative_to(directory).as_posix())
    obsolete = actual - expected.keys()
    require(not obsolete, f"review obsolete generated files: {sorted(obsolete)[:3]}")
    for name,content in expected.items():
        path = directory/name
        require(not PurePosixPath(name).is_absolute() and ".." not in Path(name).parts and
                "\\" not in name and ":" not in name and
                path.suffix in {".rs",".dfa"} and
                (path.suffix != ".rs" or len(content.splitlines())<=500), "invalid generated file")
        if write:
            path.parent.mkdir(parents=True, exist_ok=True)
            if path.exists():
                require(path.stat().st_nlink==1, "refuse multiply-linked output")
            if not path.exists() or path.stat().st_size != len(content) or path.read_bytes()!=content:
                path.write_bytes(content)
        require(path.is_file() and path.stat().st_size==len(content) and path.read_bytes()==content,
                "missing or stale control model: "+name)


def generate(ledger: dict, write: bool = False) -> dict:
    projections = projects(ledger)
    files = render(projections)
    reconcile(TARGET,files,write)
    links = {}
    for projection in projections.values():
        for call in projection.calls:
            row = call.wire
            links[row["id"]] = dict(owner=row["owner"],contract_sha256=row["contract_sha256"],
                                    modes=list(MODES))
    enabled = {k for k,r in ledger.items() if r["authority"]=="api.scaleway.com"
               and r["owner"] and r["owner"]<=ACTIVE}
    require(enabled and enabled==links.keys(), "control operation set does not match ledger")
    return links


def main():
    parser = argparse.ArgumentParser(description=__doc__,allow_abbrev=False)
    parser.add_argument("--write",action="store_true",help="update generated files after review")
    args = parser.parse_args()
    try:
        build_parser()
        ledger = {row["id"]:row for row in map(load_json,LEDGER.read_bytes().splitlines())}
        checked = generate(ledger,args.write)
        print(f"Scaleway typed control catalog: {len(checked)} operations through checkpoint {ACTIVE}")
    except (OSError,ValueError,TypeError,KeyError,IndexError,RecursionError,subprocess.SubprocessError) as error:
        print(f"Scaleway control catalog: {error}",file=sys.stderr)
        return 1
    return 0


if __name__=="__main__":
    raise SystemExit(main())
