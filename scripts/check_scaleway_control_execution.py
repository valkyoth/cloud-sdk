#!/usr/bin/env python3
"""Bind catalog identities to completed exact-wire tests, not just Rust declarations."""

from __future__ import annotations

import argparse
from collections import defaultdict
import re
import subprocess
import sys

from check_scaleway_coverage import LEDGER, MODES
from generate_scaleway_control import generate
from provider_drift_model import read_bounded_bytes
from scaleway_compatibility import require
from scaleway_field_graph import canonical
from scaleway_inventory import ROOT, load_json
from scaleway_source_fetch import InventoryError

REPORT = LEDGER.with_name("control-execution.jsonl")
TEST = re.compile(r"control::api::tests::(?:[A-Za-z0-9_]+::)+[A-Za-z0-9_]+")
MAXIMUM = 4 * 1024 * 1024


def observe(lines, bindings: dict) -> dict:
    modes = defaultdict(lambda: defaultdict(set))
    for line in lines:
        if not line.startswith("SCW-EXCHANGE"):
            continue
        _, key, mode, test = line.split()
        require(key in bindings and mode in MODES and TEST.fullmatch(test), "invalid execution trace")
        modes[key][test].add(mode)
    missing = sorted(bindings.keys() - modes.keys())
    if missing:
        raise InventoryError(f"{len(missing)} control operations without a fixture, first: {missing[:5]}")
    for key, tests in modes.items():
        require(all(set(MODES) == hits for hits in tests.values()), f"missing execution mode for {key}")
    return {key: sorted(tests) for key, tests in modes.items()}


def rows(tests: dict, bindings: dict) -> bytes:
    require(tests and tests.keys() == bindings.keys(), "control test and operation sets differ")
    for key, names in tests.items():
        require(isinstance(names,list) and names and all(TEST.fullmatch(name) for name in names)
                and names == sorted(set(names)), f"unknown test identity for {key}")
    return b"".join(canonical(dict(id=key,tests=tests[key],**bindings[key])) + b"\n"
                    for key in sorted(tests))


def verified(bindings: dict) -> dict:
    report = read_bounded_bytes(REPORT, "Scaleway control execution", MAXIMUM)
    tests = {}
    for entry in map(load_json,report.splitlines()):
        key = entry["id"]
        require(key not in tests, "duplicate control operation evidence")
        tests[key] = entry["tests"]
    require(report == rows(tests,bindings), "stale control execution record")
    return bindings


def measure(bindings: dict) -> bytes:
    command = ["cargo", "test", "--locked", "--offline", "-p", "cloud-sdk-scaleway",
               "--all-features", "--lib", "control::api::tests::", "--",
               "--nocapture", "--test-threads=1"]
    outcome = subprocess.run(command, cwd=ROOT, timeout=1800, stdout=subprocess.PIPE)
    if outcome.returncode:
        # Test fixtures use synthetic local inputs only.
        sys.stderr.buffer.write(outcome.stdout[-4096:])
        raise InventoryError("typed control execution tests failed")
    require(len(outcome.stdout) <= MAXIMUM * 8, "oversized control test report")
    return rows(observe(outcome.stdout.decode("utf-8").splitlines(), bindings), bindings)


def main():
    parser = argparse.ArgumentParser(description=__doc__,allow_abbrev=False)
    parser.add_argument("--write",action="store_true",help="record the completed fixtures")
    args = parser.parse_args()
    try:
        ledger = {r["id"]:r for r in map(load_json,LEDGER.read_bytes().splitlines())}
        bindings = generate(ledger)
        actual = measure(bindings)
        if args.write:
            require(not REPORT.is_symlink() and (not REPORT.exists() or
                    REPORT.is_file() and REPORT.stat().st_nlink==1), "invalid report file")
            REPORT.write_bytes(actual)
        verified(bindings)
        require(actual == read_bounded_bytes(REPORT,"Scaleway test traces",MAXIMUM),
                "control fixtures changed; review and record the successful tests")
        print(f"Scaleway control: {len(bindings)} operations executed in each of: {', '.join(MODES)}")
    except (OSError,ValueError,TypeError,KeyError,IndexError,RecursionError,subprocess.SubprocessError) as error:
        print(f"Scaleway runtime coverage: {error}",file=sys.stderr)
        return 1
    return 0


if __name__=="__main__":
    raise SystemExit(main())
