#!/usr/bin/env python3
"""Reproduce the canonical SBOMs and package archives in two clean clones of HEAD."""

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

from check_cratesio_archives import inspect
from check_release_provenance import PACKAGE_PATCHES

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ("cloud-sdk-sanitization", "cloud-sdk", "cloud-sdk-reqwest",
            "cloud-sdk-testkit", "cloud-sdk-hetzner", "cloud-sdk-cratesio",
            "cloud-sdk-scaleway")


def git(root, *arguments):
    return subprocess.check_output(["git", *arguments], cwd=root, text=True).strip()


def clean_head(root):
    if git(root, "status", "--porcelain", "--untracked-files=all"):
        raise ValueError("candidate reproduction requires a clean repository")
    return git(root, "rev-parse", "HEAD")


def package_command(name):
    command = ["cargo", "package", "--locked", "--offline", "--no-verify",
               "--all-features", "-p", name]
    # Unrelated overrides leave [[patch.unused]] in the archived lockfile
    # and change the digest relative to the release provenance check.
    for patch in PACKAGE_PATCHES[name]:
        command.extend(("--config", patch))
    return command


def package_prefix(root, name):
    package = tomllib.loads((root / "crates" / name / "Cargo.toml").read_text("utf-8"))
    version = package["package"]["version"]
    if isinstance(version, dict):
        manifest = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))
        version = manifest["workspace"]["package"]["version"]
    return f"{name}-{version}"


def packages(root, target):
    results = {}
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target), AWS_LC_SYS_USE_SYSTEM="0")
    for name in PACKAGES:
        prefix = package_prefix(root, name)
        subprocess.run(package_command(name), cwd=root, env=environment, check=True)
        archive = target / "package" / f"{prefix}.crate"
        members = inspect(archive, prefix)
        results[name] = (hashlib.sha256(archive.read_bytes()).hexdigest(), members)
    return results


def check_sboms(clone):
    # Each independently regenerated graph must equal the same committed
    # canonical document. The freshness gate also checks graph completeness.
    subprocess.run(["scripts/check_sbom_freshness.sh"], cwd=clone,
                   env=dict(os.environ, CARGO_NET_OFFLINE="true"), check=True)


def reproduce(root=ROOT, builder=packages, verify_sboms=check_sboms):
    reviewed = clean_head(root)
    results = []
    with tempfile.TemporaryDirectory(prefix="cloud-sdk-candidate-clones-") as temporary:
        for index in range(2):
            clone = Path(temporary) / f"clone-{index}"
            subprocess.run(["git", "clone", "--local", "--no-hardlinks", "--no-checkout",
                            str(root), str(clone)], check=True)
            subprocess.run(["git", "checkout", "--detach", reviewed], cwd=clone, check=True)
            if clean_head(clone) != reviewed:
                raise ValueError("candidate clone differs from reviewed HEAD")
            verify_sboms(clone)
            results.append(builder(clone, Path(temporary) / f"target-{index}"))
            if clean_head(clone) != reviewed:
                raise ValueError("package creation modified a candidate clone")
    if clean_head(root) != reviewed:
        raise ValueError("candidate changed during reproduction")
    if set(results[0]) != set(PACKAGES) or results[0] != results[1]:
        raise ValueError("candidate archives are incomplete or not reproducible")
    return reviewed, results[0]


def main():
    try:
        reviewed, results = reproduce()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"candidate reproduction failed: {error}") from error
    print(f"Two clean clones reproduced four canonical SBOMs and {len(results)} packages at {reviewed}:")
    for name, (digest, members) in results.items():
        print(f"  {name}: {digest} ({len(members)} files)")
    print("Archive reproduction only; packaged compile verification is a separate gate.")


if __name__ == "__main__":
    main()
