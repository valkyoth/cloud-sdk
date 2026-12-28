"""Bind schema pattern names to compact canonical table bytes from our locked offline DFA tool."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import struct
import subprocess

from scaleway_compatibility import require
from scaleway_inventory import ROOT


def table(classes: list, steps: list, accept: list) -> bytes:
    require(len(classes) == 256 and sorted(set(classes)) == list(range(classes[-1] + 1))
            and classes == sorted(classes), "invalid byte classes")
    width = classes[-1] + 1
    count, remainder = divmod(len(steps), width)
    require(not remainder and 0 < count <= 65535 and accept
            and all(type(n) is int and 0 <= n < count for n in steps + accept),
            "invalid automaton state or table length")
    accepting = set(accept)
    values = bytearray(classes)
    for i in range(count):
        values.extend(struct.pack(f"<{width + 1}H", int(i in accepting), *steps[width*i:width*(i+1)]))
    return bytes(values)


def filename(pattern: str) -> str:
    return "patterns/" + hashlib.sha256(pattern.encode()).hexdigest() + ".dfa"


def compile_patterns(patterns: set[str]) -> dict[str, bytes]:
    require(patterns and len(patterns) <= 256, "pattern count")
    for expression in patterns:
        require(expression.isascii() and expression.isprintable()
                and 0 < len(expression) <= 1024, "invalid expression")
        require(r"\s" not in expression or expression == r"^[^\s]+$", "review Go whitespace")
        require(r"\w" not in expression or not any(k in expression for k in ("\\\\", r"\W")),
                "review Go word classes")
    ordered = sorted(patterns)
    manifest = ROOT / "tools/prepared-coverage-check/Cargo.toml"
    cargo = ["cargo", "build", "--locked", "--quiet", "--manifest-path", str(manifest),
             "--bin", "scaleway-patterns", "--message-format=json-render-diagnostics"]
    built = subprocess.run(cargo, cwd=ROOT, timeout=300, check=True, stdout=subprocess.PIPE)
    binary, = [Path(row["executable"]) for row in map(json.loads, built.stdout.splitlines())
               if row.get("executable") and row["target"]["name"] == "scaleway-patterns"]
    result = subprocess.run([str(binary)], input="\n".join(ordered).encode(), cwd=ROOT,
                            check=True, timeout=20, stdout=subprocess.PIPE)
    return {filename(p): table(*json.loads(line))
            for p, line in zip(ordered, result.stdout.splitlines(), strict=True)}
