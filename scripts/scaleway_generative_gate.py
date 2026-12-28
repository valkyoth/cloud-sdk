"""Offline contract/test association for the serverless data plane."""

from collections import Counter
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
LEDGER = ROOT / "provider-drift/scaleway/contracts.jsonl"
CASES = ROOT / "scripts/scaleway_generative_cases.json"
CHECKPOINT = 74
MODES = ["blocking", "send", "local"]
MODULE = {72: "", 73: "batch::", 74: "events::"}


def index(records):
    result = {}
    for entry in records:
        name = entry["id"]
        if name in result:
            raise SystemExit(f"duplicate operation: {name}")
        result[name] = entry
    return result


def verify(cases, ledger):
    if set(cases) != set(ledger):
        raise SystemExit(f"operation drift: {sorted(set(cases) ^ set(ledger))}")
    if Counter(row["owner"] for row in ledger.values()) != {72: 5, 73: 6, 74: 3}:
        raise SystemExit("expected 5 JSON, 6 audio/batch and 3 streaming rows")
    tests = set()
    for name, contract in ledger.items():
        expected = cases[name]
        for key in ("owner", "method", "path", "contract_sha256"):
            if expected[key] != contract[key]:
                raise SystemExit(f"{name}: {key} mismatch")
        if (
            contract["required_modes"] != MODES
            or contract["authority"] != "api.scaleway.ai"
            or contract["auth"] != "bearer"
            or contract["disposition"] != "supported"
            or contract["responses"] != ["200"]
            or contract["progress"]["rate"] != "Generative"
        ):
            raise SystemExit(f"{name}: policy drift")
        test = expected["test"]
        owner = contract["owner"]
        match = re.fullmatch(r"generative_apis/v1/OpenaiApi/([a-zA-Z]+)(/sse)?", name)
        if not match or bool(match.group(2)) != (owner == 74):
            raise SystemExit(f"{name}: invalid operation name")
        rust = re.sub(r"([A-Z])", r"_\1", match.group(1)).lower()
        suffix = "_sse" if owner == 74 else ""
        if test in tests or test != f"generative::tests::{MODULE[owner]}{rust}{suffix}":
            raise SystemExit(f"{name}: invalid test binding")
        tests.add(test)
    return tests


def main():
    with LEDGER.open(encoding="utf-8") as source:
        rows = (json.loads(line) for line in source)
        ledger = index(row for row in rows if row["owner"] in range(72, CHECKPOINT + 1))
    cases = index(json.loads(CASES.read_text(encoding="utf-8")))
    tests = verify(cases, ledger)
    run = subprocess.run(
        [
            "cargo", "test", "--offline", "--locked", "-p", "cloud-sdk-scaleway",
            "--no-default-features", "--features", "generative", "--lib",
            "generative::", "--", "--format=pretty", "--color=never",
        ],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=False,
    )
    if run.returncode:
        raise SystemExit(run.stdout)
    passed = {
        line.split()[1] for line in run.stdout.splitlines()
        if line.startswith("test generative::") and line.endswith(" ... ok")
    }
    if tests - passed:
        raise SystemExit(f"missing passing fixtures: {sorted(tests - passed)}")
    print(json.dumps({
        "checkpoint": CHECKPOINT, "modes": MODES, "count": len(cases),
        "exercised": list(cases.values()),
    }, sort_keys=True))


if __name__ == "__main__":
    main()
