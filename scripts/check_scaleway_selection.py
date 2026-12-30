#!/usr/bin/env python3
"""Check the first Scaleway release's proposed selection without a publish command."""

from copy import deepcopy
from pathlib import Path
import sys

import release_crates as release


EXPECTED = (
    "cloud-sdk-sanitization",
    "cloud-sdk",
    "cloud-sdk-reqwest",
    "cloud-sdk-testkit",
    "cloud-sdk-hetzner",
    "cloud-sdk-cratesio",
    "cloud-sdk-scaleway",
)


def check_readmes(stage, root, core, provider):
    if root != core:
        raise ValueError("the repository and cloud-sdk README differ")
    for doc in (root, provider):
        if any(fragment in doc.lower() for fragment in
               ("`scaleway` branch", "/blob/scaleway/", "/tree/scaleway/")):
            raise ValueError("README depends on the temporary Scaleway branch")
    statuses = [line.split("|")[2].strip() for line in root.splitlines()
                if line.startswith("| [Scaleway](") and line.count("|") == 4]
    if statuses != ["\u2705 Ready to use"]:
        raise ValueError("expected one ready Scaleway provider row")
    if stage == "candidate":
        if "not yet published" not in provider:
            raise ValueError("candidate README publication notice missing")
        return
    if stage != "public":
        raise ValueError("unexpected Scaleway release stage")
    stale = ("review candidate", "not yet published", "after publication")
    if any(fragment in doc.lower() for doc in (root, provider) for fragment in stale):
        raise ValueError("candidate-only Scaleway text in a public README")


def check_version_matrix(plan, document):
    """Compare only the current package table, not historical checkpoints."""
    overview = document.split("\n## ", 1)[0]
    rows = [line for line in overview.splitlines() if line.startswith("|")][2:]
    expected = []
    for package in EXPECTED:
        entry = plan["crates"][package]
        previous = entry["previous_version"]
        baseline = "none" if previous == "none" else f"`{previous}`"
        expected.append(
            f"| `{package}` | {baseline} | `{entry['version']}` | `{entry['change']}` |"
        )
    if rows != expected:
        raise ValueError("current crate version matrix differs from the release plan or order")


def preview(plan, packages):
    if (plan["version"] != "1.2.0" or plan["baseline"] != "1.1.4"
            or plan["stage"] not in ("candidate", "public")):
        raise ValueError("unexpected first Scaleway release context")
    if set(plan["crates"]) != set(EXPECTED) or tuple(release.PUBLISH_ORDER) != EXPECTED:
        raise ValueError("unexpected package set or order")
    active = release.publication_allowed(plan)
    if release.publish_plan(plan) != (EXPECTED if active else ()):
        raise ValueError("inconsistent selection at current stage")
    # Keep the actual plan immutable. Exercise the same dependency/previous-tag
    # checks as the public stage without manufacturing a second plan on disk.
    simulated = deepcopy(plan)
    simulated["stage"] = "public"
    for package, entry in simulated["crates"].items():
        previous = "none" if package == "cloud-sdk-scaleway" else plan["baseline"]
        if entry["previous_version"] != previous or entry["version"] != plan["version"]:
            raise ValueError(f"{package}: unexpected release history")
        entry["publish"] = True
        release.validate_plan_entry(package, entry, plan["version"], "public")
    release.validate_repository_train(simulated)
    release.validate_facade_previous_version(simulated)
    release.verify_publish_order(packages, simulated)
    if release.publish_plan(simulated) != EXPECTED:
        raise ValueError("public selection differs from the seven-package alignment")
    return EXPECTED


if __name__ == "__main__":
    try:
        actual = release.release_plan(release.DEFAULT_PLAN)
        root = Path(__file__).resolve().parents[1]
        check_version_matrix(actual, (root / "docs/CRATE_VERSION_MATRIX.md").read_text(encoding="utf-8"))
        check_readmes(actual["stage"], *((root / path).read_text(encoding="utf-8")
                                        for path in ("README.md", "crates/cloud-sdk/README.md",
                                                     "crates/cloud-sdk-scaleway/README.md")))
        workspace = release.workspace_packages(release.cargo_metadata())
        order = preview(actual, workspace)
    except (OSError, KeyError, ValueError, RuntimeError) as error:
        print(f"Scaleway release selection: {error}", file=sys.stderr)
        raise SystemExit(1) from None
    print(f"Stage: {actual['stage']}; verified public order (no publication):", *order)
