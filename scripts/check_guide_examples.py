#!/usr/bin/env python3
"""Run offline Markdown examples against Cargo's actual library artifacts."""

import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def libraries(crates: tuple[str, ...]) -> list[str]:
    result = subprocess.run(
        ["cargo", "build", "--locked", "--all-features", *(arg for name in crates for arg in ("-p", name)),
         "--message-format", "json-render-diagnostics"], cwd=ROOT, check=True,
        stdout=subprocess.PIPE, text=True, timeout=600)
    packages, directories = {}, set()
    for entry in map(json.loads, result.stdout.splitlines()):
        if entry["reason"] != "compiler-artifact":
            continue
        directories.update(str(Path(file).parent) for file in entry["filenames"])
        if "lib" not in entry["target"]["kind"]:
            continue
        name = entry["target"]["name"]
        if not name.startswith("cloud_sdk"):
            continue
        artifact, = [file for file in entry["filenames"] if file.endswith(".rlib")]
        if name in packages:
            raise ValueError(f"ambiguous {name} example dependency")
        packages[name] = Path(artifact)
    args = []
    for path in sorted(directories):
        args.extend(["-L", "dependency=" + path])
    for name, file in packages.items():
        args.extend(["--extern", f"{name}={file}"])
    return args


def check(label: str, guides: list[Path], *packages: str) -> None:
    if not guides:
        raise ValueError(f"no {label} example guides found")
    args = libraries(packages)
    for path in guides:
        for line in path.read_text("utf-8").splitlines():
            if line.startswith("```rust") and "ignore" in line:
                raise ValueError(f"{path.name}: use a checked example or no_run")
        run = subprocess.run(["rustdoc", "--edition=2024", "--test", str(path), *args],
                             cwd=ROOT, timeout=180, check=False)
        if run.returncode:
            raise SystemExit(f"{label}: {path.name} examples failed")
    print(f"{label}: {len(guides)} Markdown example guides passed")


if __name__ == "__main__":
    guides = [path for path in sorted((ROOT / "docs").glob("*.md"))
              if not path.name.startswith("SCALEWAY_") and "```rust" in path.read_text("utf-8")]
    check("SDK", guides, "cloud-sdk", "cloud-sdk-hetzner", "cloud-sdk-cratesio", "cloud-sdk-testkit")
