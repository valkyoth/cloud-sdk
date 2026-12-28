#!/usr/bin/env python3
"""Replay each data-plane evidence producer in a fresh offline test process."""

import subprocess
import sys

from scaleway_compatibility import require
from scaleway_inventory import ROOT
from scaleway_s3_inventory import execution_links as s3_links

# Accepted evidence cannot rely on another test populating the same counters.
SUITES = (
    ("s3", "storage::tests::coverage::every_supported_contract_executes", 57, s3_links),
)


def exercise(feature: str, test: str) -> None:
    command = ["cargo", "test", "--offline", "--locked", "-p", "cloud-sdk-scaleway",
               "--no-default-features", "--features", feature, "--lib", test,
               "--", "--exact", "--format=pretty", "--color=never", "--test-threads=1"]
    result = subprocess.run(command, cwd=ROOT, timeout=1800, stdout=subprocess.PIPE)
    require(result.returncode == 0, f"{feature} fixtures failed")
    require(len(result.stdout) <= 64 * 1024, "oversized protocol fixture output")
    tests = [line for line in result.stdout.decode("utf-8").splitlines() if line.startswith("test ")]
    require(len(tests) == 2 and tests[0] == f"test {test} ... ok"
            and tests[1].startswith("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            f"{feature} missing or incomplete isolated evidence")


def combined(control: dict, *, replay: bool) -> dict:
    result = dict(control)
    for feature, test, expected_count, links in SUITES:
        observed = links()
        require(len(observed) == expected_count, f"{feature} incomplete protocol inventory")
        require(result.keys().isdisjoint(observed), f"{feature} duplicate evidence source")
        if replay:
            exercise(feature, test)
        result.update(observed)
    return result


if __name__ == "__main__":
    try:
        protocols = combined({}, replay=True)
        print(f"Scaleway isolated data planes: {len(protocols)} operations across {len(SUITES)} suites")
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.SubprocessError) as error:
        print(f"Scaleway protocol evidence: {error}", file=sys.stderr)
        raise SystemExit(1) from None
