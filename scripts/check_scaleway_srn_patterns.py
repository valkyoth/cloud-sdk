#!/usr/bin/env python3
"""Exercise the public Rust SRN parser against every locked control schema branch."""

from __future__ import annotations

from collections import Counter
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from check_scaleway_coverage import schemas
from check_scaleway_inventory import LOCK, build_parser
from scaleway_inventory import ROOT, load_json

UUID = "11111111-1111-4111-8111-111111111111"
SEGMENT = r"[^/]+"


def patterns(node, field=""):
    """Walk the full documents, including unused definitions and inline schemas."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "pattern" and (field.endswith("srn") or "srn:" in str(value)):
                if not isinstance(value, str):
                    raise ValueError(f"invalid SRN pattern: {value!r}")
                yield value
            else:
                yield from patterns(value, key)
    elif isinstance(node, list):
        for value in node:
            yield from patterns(value, field)


def witnesses(pattern: str):
    """Expand only the anchored grammar used by the snapshots; never skip a branch."""
    if not pattern.startswith("^") or not pattern.endswith("$"):
        raise ValueError(f"unanchored SRN pattern: {pattern}")
    expression = pattern[1:-1]
    if expression.startswith("(") and expression.endswith(")"):
        branches = expression[1:-1].split("|")
    else:
        branches = [expression]
    for branch in branches:
        authority, separator, path = branch.partition(r"\." + SEGMENT + "/")
        if not separator or not re.fullmatch("srn://[a-z][a-z0-9-]*", authority) or "*" in path:
            raise ValueError(f"unreviewed SRN syntax: {branch}")
        # Replace the whole wildcard before splitting: the regex itself contains a slash.
        parts = path.replace(SEGMENT, "*").split("/")
        for i, part in enumerate(parts):
            if part == "*" and i:
                if authority == "srn://secret-manager" and parts[i - 1] == "versions":
                    parts[i] = "1"
                else:
                    parts[i] = {"regions": "fr-par", "zones": "fr-par-1"}.get(parts[i - 1], UUID)
            elif not re.fullmatch("[a-z][a-z0-9-]*", part):
                raise ValueError(f"unreviewed SRN segment: {branch}")
        value = authority + ".scw.eu/" + "/".join(parts)
        if not re.fullmatch(branch, value) or not re.fullmatch(pattern, value):
            raise ValueError(f"witness does not match {branch}: {value}")
        yield value


def compile_probe(output: Path) -> None:
    build = subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--lib", "--no-default-features",
         "-p", "cloud-sdk-scaleway", "--message-format", "json-render-diagnostics"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, timeout=600)
    artifacts = [entry for entry in map(json.loads, build.stdout.splitlines())
                 if entry["reason"] == "compiler-artifact"]
    library, = [file for entry in artifacts if entry["target"]["name"] == "cloud_sdk_scaleway"
                for file in entry["filenames"] if file.endswith(".rlib")]
    dirs = {Path(file).parent for entry in artifacts for file in entry["filenames"]}
    search = [arg for path in sorted(dirs) for arg in ("-L", f"dependency={path}")]
    subprocess.run(
        ["rustc", "--edition=2024", "-Dwarnings", "--extern", f"cloud_sdk_scaleway={library}",
         *search, "scripts/scaleway_srn_probe.rs", "-o", output],
        cwd=ROOT, check=True, timeout=120)


def main() -> None:
    build_parser()
    counts = Counter()
    for _, schema in schemas(load_json(LOCK.read_bytes())):
        counts.update(patterns(schema))
    values = [value for pattern in sorted(counts) for value in witnesses(pattern)]
    print(f"Scaleway: {counts.total()} declarations, {len(counts)} distinct SRN patterns, "
          f"{len(values)} branches", flush=True)
    if (counts.total(), len(counts), len(values)) != (188, 167, 168):
        raise ValueError("review changed SRN pattern coverage against the inventory lock")
    with TemporaryDirectory(prefix="scaleway-srn-") as directory:
        probe = Path(directory) / "probe"
        compile_probe(probe)
        subprocess.run([probe], input="\n".join(values) + "\n", text=True, check=True, timeout=30)


if __name__ == "__main__":
    main()
