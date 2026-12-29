#!/usr/bin/env python3
"""Validate archive contents and the isolated package test commands."""

import io
from pathlib import Path
import subprocess
import tarfile
import tempfile
from unittest.mock import patch

import check_packaged_tests as packaged
from check_cratesio_archives import LICENSES, ROOT, inspect
from check_candidate_reproduction import PACKAGES
from check_release_provenance import PACKAGE_PATCHES


def test_isolated_packages():
    with tempfile.TemporaryDirectory() as temporary:
        destination = Path(temporary)
        try:
            packaged.unpack(destination, destination)
        except FileNotFoundError:
            pass
        else:
            raise AssertionError("missing package archive accepted")

        with patch.object(packaged.subprocess, "run") as run:
            packaged.run_tests(destination)
        calls = run.call_args_list
        assert len(calls) == len(PACKAGES) + 1
        for item in calls:
            assert item.kwargs["cwd"] == destination and item.kwargs["check"] is True
            assert item.kwargs["env"]["AWS_LC_SYS_USE_SYSTEM"] == "0"
        manifests = [call.args[0] for call in calls if "--all-features" in call.args[0]]
        assert len(manifests) == len(PACKAGES)
        for package, command in zip(PACKAGES, manifests, strict=True):
            patches = [arg for value in PACKAGE_PATCHES[package] for arg in ("--config", value)]
            assert command == [
                "cargo", "test", "--locked", "--manifest-path", f"crates/{package}/Cargo.toml",
                *patches, "--all-features",
            ]
        roots = [call.args[0] for call in calls if "--no-run" in call.args[0]]
        assert len(roots) == 1 and roots[0][-2:] == ["--features", "blocking-rustls-webpki-roots"]

        failure = subprocess.CalledProcessError(101, "cargo test")
        with patch.object(packaged.subprocess, "run", side_effect=failure) as run:
            try:
                packaged.run_tests(destination)
            except subprocess.CalledProcessError as error:
                assert error is failure and run.call_count == 1
            else:
                raise AssertionError("packaged test failure ignored")


def main():
    licenses = {name: (ROOT / name).read_bytes() for name in LICENSES}
    for package in PACKAGES:
        for name, content in licenses.items():
            path = ROOT / "crates" / package / name
            assert path.is_file() and not path.is_symlink() and path.read_bytes() == content, path

    prefix = "cloud-sdk-cratesio-1.1.0"
    required = [f"{prefix}/{name}" for name in
                ("Cargo.toml", "Cargo.lock", "README.md", "src/lib.rs")]
    cases = [(extra, licenses) for extra in (
        None, f"{prefix}/../escape", f"{prefix}/.env", f"{prefix}/token.key",
        f"{prefix}/tests/fixtures/robot-api/client_methods.tsv",
        f"{prefix}/tests/fixtures/robot-wire/v0.42.0.json",
        required[0], "/absolute", "symlink",
    )]
    for name, content in licenses.items():
        cases.append((None, {k: v for k, v in licenses.items() if k != name}))
        cases.append((None, {**licenses, name: b"!" + content[1:]}))
        cases.append((None, {**licenses, name: content + b"!"}))
    with tempfile.TemporaryDirectory() as directory:
        for extra, texts in cases:
            path = Path(directory) / "test.crate"
            valid = extra is None and texts == licenses
            with tarfile.open(path, "w:gz") as archive:
                for name, content in texts.items():
                    member = tarfile.TarInfo(f"{prefix}/{name}")
                    member.size = len(content)
                    archive.addfile(member, io.BytesIO(content))
                for name in required + ([] if extra is None else [extra]):
                    member = tarfile.TarInfo(name)
                    if name == "symlink":
                        member.type = tarfile.SYMTYPE
                        member.linkname = "/outside"
                        archive.addfile(member)
                    else:
                        member.size = 1
                        archive.addfile(member, io.BytesIO(b"x"))
            try:
                inspect(path, prefix)
            except ValueError:
                assert not valid
            else:
                assert valid, extra
    test_isolated_packages()
    print(f"{len(cases)} archive member cases, {len(PACKAGES)} license pairs and package test gate passed.")


if __name__ == "__main__":
    main()
