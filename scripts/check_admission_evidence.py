#!/usr/bin/env python3
"""Bind dependency admission records to the reviewed Cargo artifacts."""
from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]

VERSION_TABLES = (
    ("pacn", "## Packages", "| Package | Version | Scope | License | Default features |", "pacn"),
    ("reqwest", "## Decision", "| Crate | Version | Role | Default features |",
     "reqwest base64-ng bytes http http-body-util hyper hyper-rustls hyper-util tokio "
     "url rustls rustls-platform-verifier webpki-roots aws-lc-rs aws-lc-sys "
     "cloud-sdk-sanitization sanitization"),
    ("serde", "## Packages", "| Package | Version | Scope | License | Default features |",
     "serde serde_json cloud-sdk-sanitization sanitization"),
    ("ssh-public-key", "## Packages", "| Package | Version | Direct features | License |",
     "base64-ng md-5 sha2"),
)


def read_toml(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


def artifact(lock, name, requirement):
    packages = [p for p in lock["package"] if p["name"] == name]
    if len(packages) != 1 or requirement != "=" + packages[0]["version"]:
        raise ValueError(f"{name}: manifest and locked artifact differ")
    package = packages[0]
    if package.get("source") != "registry+https://github.com/rust-lang/crates.io-index":
        raise ValueError(f"{name}: unreviewed source")
    if re.fullmatch(r"[a-f0-9]{64}", package.get("checksum", "")) is None:
        raise ValueError(f"{name}: missing registry checksum")
    return package["version"], package["checksum"]


def features(dependency, expected):
    if dependency.get("default-features") is not False or dependency.get("features", []) != expected:
        raise ValueError("unreviewed direct feature selection")


def validate_version_tables(root, lock):
    for label, heading, header, names in VERSION_TABLES:
        path = root / f"docs/dependency-admission-{label}.md"
        lines = path.read_text(encoding="utf-8").splitlines()
        if lines.count(heading) != 1:
            raise ValueError(f"{path.name}: missing or duplicate admission section")
        section = "\n".join(lines[lines.index(heading) + 1:]).split("\n## ", 1)[0].strip()
        table = section.split("\n\n", 1)[0].splitlines()
        columns = header.count("|") - 1
        if table[:2] != [header, "|" + " --- |" * columns]:
            raise ValueError(f"{path.name}: malformed admission table")
        seen = set()
        for line in table[2:]:
            cells = line.split("|")
            if len(cells) != columns + 2 or cells[0] or cells[-1]:
                raise ValueError(f"{path.name}: malformed admission row")
            name, version = (cell.strip() for cell in cells[1:3])
            if not re.fullmatch(r"`[a-z0-9_-]+`", name):
                raise ValueError(f"{path.name}: malformed package name")
            name = name[1:-1]
            versions = [p["version"] for p in lock["package"] if p["name"] == name]
            if name in seen or len(versions) != 1 or version != f"`{versions[0]}`":
                raise ValueError(f"{path.name}: duplicate, ambiguous or stale version for {name}")
            seen.add(name)
        if seen != set(names.split()):
            raise ValueError(f"{path.name}: admitted package inventory changed")


def validate_tokio(root, dependency, lock):
    features(dependency, [])
    version, checksum = artifact(lock, "tokio", dependency["version"])
    fixture = root / "tests/reqwest-feature-unification"
    direct = read_toml(fixture / "Cargo.toml")["dependencies"]["tokio"]
    features(direct, ["rt"])
    for path, pin in ((fixture, direct["version"]), (root / "fuzz", dependency["version"])):
        if artifact(read_toml(path / "Cargo.lock"), "tokio", pin) != (version, checksum):
            raise ValueError(f"{path.name}: inconsistent Tokio archive")
    document = (root / "docs/dependency-admission-reqwest.md").read_text(encoding="utf-8")
    recorded = [line for line in document.splitlines() if line.startswith("Tokio registry SHA-256:")]
    if recorded != [f"Tokio registry SHA-256: `{checksum}`."]:
        raise ValueError("Tokio admission is stale or ambiguous")


def validate_pacn(root, dependency, lock):
    features(dependency, [])
    pin = dependency["version"]
    version, checksum = artifact(lock, "pacn", pin)
    if artifact(read_toml(root / "fuzz/Cargo.lock"), "pacn", pin) != (version, checksum):
        raise ValueError("inconsistent pacn archive")
    document = (root / "docs/dependency-admission-pacn.md").read_text(encoding="utf-8")
    recorded = [line for line in document.splitlines() if line.startswith("Registry SHA-256:")]
    if recorded != [f"Registry SHA-256: `{checksum}`."]:
        raise ValueError("pacn admission is stale or ambiguous")
    provider = read_toml(root / "crates/cloud-sdk-scaleway/Cargo.toml")
    if provider["dependencies"]["pacn"] != {"workspace": True, "optional": True}:
        raise ValueError("pacn must remain an optional workspace dependency")
    users = {key for key, items in provider["features"].items() if "dep:pacn" in items}
    if users != {"ingestion", "remote-read"}:
        raise ValueError("unreviewed pacn feature selection")


def validate(root):
    manifest = read_toml(root / "Cargo.toml")
    dependency = manifest["workspace"]["dependencies"]["rustix"]
    features(dependency, ["fs", "process", "std"])
    workspace_lock = read_toml(root / "Cargo.lock")
    validate_version_tables(root, workspace_lock)
    validate_pacn(root, manifest["workspace"]["dependencies"]["pacn"], workspace_lock)
    validate_tokio(root, manifest["workspace"]["dependencies"]["tokio"], workspace_lock)
    version, checksum = artifact(workspace_lock, "rustix", dependency["version"])
    document = (root / "docs/dependency-admission-rustix.md").read_text(encoding="ascii")
    if (f"Admit exact `rustix {version}`" not in document
            or f"- Version: `{version}`" not in document
            or f"- Registry checksum:\n  `{checksum}`" not in document):
        raise ValueError("rustix admission is stale")
    tool = root / "tools/prepared-coverage-check"
    dependencies = read_toml(tool / "Cargo.toml")["dependencies"]
    allowed_features = {
        "syn": ["full", "parsing", "visit"],
        "saphyr": [], "saphyr-parser": [],
        "regex-automata": ["dfa-build", "syntax", "unicode-gencat"],
    }
    if dependencies.keys() != allowed_features.keys():
        raise ValueError("unreviewed checker dependency")
    lock = read_toml(tool / "Cargo.lock")
    document = (root / "docs/dependency-admission-prepared-coverage.md").read_text(encoding="ascii")
    for name, dependency in dependencies.items():
        features(dependency, allowed_features[name])
        version, checksum = artifact(lock, name, dependency["version"])
        if f"| `{name}` | `{version}` | `{checksum}` |" not in document.splitlines():
            raise ValueError(f"{name}: admission artifact is stale")
        versions = re.findall(rf"^\| `{re.escape(name)}` \| `([^`]+)` \|", document, re.M)
        if len(versions) != 2 or set(versions) != {version}:
            raise ValueError(f"{name}: conflicting admission versions")


def main():
    try:
        validate(ROOT)
    except (OSError, UnicodeError, ValueError, KeyError, TypeError) as error:
        print(f"admission evidence: {error}", file=sys.stderr)
        return 1
    print("Reqwest, Serde and SSH key admissions match Cargo.lock; pacn, Tokio, rustix and checker pins, features and checksums match.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
