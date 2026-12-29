#!/usr/bin/env python3
"""Exercise the published layout, including test-only files omitted by cargo package verification."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

from check_candidate_reproduction import PACKAGES, ROOT, package_prefix
from check_cratesio_archives import inspect
from check_release_provenance import PACKAGE_PATCHES


def unpack(archives, destination):
    crates = destination / "crates"
    crates.mkdir()
    for package in PACKAGES:
        prefix = package_prefix(ROOT, package)
        path = archives / f"{prefix}.crate"
        inspect(path, prefix)
        with tarfile.open(path, "r:gz") as archive:
            archive.extractall(crates, filter="data")
        (crates / prefix).rename(crates / package)


def run_tests(destination):
    # Cargo interprets the reviewed relative patches from the current directory.
    # No package may resolve its SDK dependencies or fixtures from the workspace.
    shutil.copyfile(ROOT / "rust-toolchain.toml", destination / "rust-toolchain.toml")
    environment = dict(os.environ, AWS_LC_SYS_USE_SYSTEM="0")
    for package in PACKAGES:
        command = ["cargo", "test", "--locked", "--manifest-path", f"crates/{package}/Cargo.toml"]
        for patch in PACKAGE_PATCHES[package]:
            command.extend(("--config", patch))
        if package == "cloud-sdk-reqwest":
            subprocess.run(
                [*command, "--no-run", "--features", "blocking-rustls-webpki-roots"],
                cwd=destination, env=environment, check=True,
            )
        subprocess.run(
            [*command, "--all-features"], cwd=destination, env=environment, check=True,
        )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="cloud-sdk-unpacked-") as directory:
        checkout = Path(directory)
        unpack(Path(sys.argv[1]), checkout)
        run_tests(checkout)
