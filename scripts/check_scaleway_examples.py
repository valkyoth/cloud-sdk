#!/usr/bin/env python3
"""Run the offline Rust examples in our Scaleway guides with this checkout's crates."""

import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def libraries() -> list[str]:
    result = subprocess.run(
        ["cargo", "build", "--locked", "--all-features", "-p", "cloud-sdk-scaleway",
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


def main():
    args = libraries()
    guides = [path for path in sorted((ROOT / "docs").glob("SCALEWAY_*.md"))
              if "```rust" in path.read_text(encoding="utf-8")]
    if not guides:
        raise ValueError("no Scaleway example guides found")
    for path in guides:
        run = subprocess.run(["rustdoc", "--edition=2024", "--test", str(path), *args],
                             cwd=ROOT, timeout=180, check=False)
        if run.returncode:
            raise SystemExit(f"Scaleway: {path.name} examples failed")
    print(f"Scaleway: {len(guides)} Markdown example guides passed")


if __name__ == "__main__":
    main()
