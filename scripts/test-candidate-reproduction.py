#!/usr/bin/env python3
"""Exercise clone provenance, clean-tree rejection and archive comparison."""

from pathlib import Path
import subprocess
import tempfile
from unittest.mock import patch

from check_candidate_reproduction import PACKAGES, check_sboms, package_command, reproduce
from check_release_provenance import PACKAGE_PATCHES
from release_crates import PUBLISH_ORDER


def main():
    assert tuple(PUBLISH_ORDER) == PACKAGES
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        (root / "fixture").write_text("reviewed\n", encoding="ascii")
        subprocess.run(["git", "add", "fixture"], cwd=root, check=True)
        subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                        "-c", "commit.gpgsign=false", "commit", "-qm", "fixture"], cwd=root, check=True)
        clones = []

        def builder(clone, target):
            assert (clone / "fixture").read_text("ascii") == "reviewed\n"
            assert not target.exists()
            clones.append(clone)
            return {name: ("digest", {"member"}) for name in PACKAGES}

        checked = []
        reproduce(root, builder, checked.append)
        assert checked == clones
        assert len(clones) == 2 and clones[0] != clones[1]
        assert all(not path.exists() for path in clones)
        with patch("check_candidate_reproduction.subprocess.run") as run:
            check_sboms(root)
            assert run.call_args.args == (["scripts/check_sbom_freshness.sh"],)
            assert run.call_args.kwargs["check"] is True
            assert run.call_args.kwargs["cwd"] == root
            assert run.call_args.kwargs["env"]["CARGO_NET_OFFLINE"] == "true"

        def stale(clone):
            if clone.name == "clone-1":
                raise subprocess.CalledProcessError(1, ["scripts/check_sbom_freshness.sh"])

        try:
            reproduce(root, builder, stale)
        except subprocess.CalledProcessError:
            assert len(clones) == 3  # Stop before building in the second clone.
        else:
            raise AssertionError("stale SBOM accepted")
        for behavior in ("mismatch", "missing", "dirty-clone", "dirty-root"):
            calls = []

            def bad(clone, target):
                calls.append(clone)
                result = builder(clone, target)
                if behavior == "mismatch" and len(calls) == 2:
                    result[PACKAGES[0]] = ("different", {"member"})
                if behavior == "missing":
                    result.pop(PACKAGES[0])
                if behavior == "dirty-clone":
                    (clone / "unexpected").write_text("dirty", encoding="ascii")
                if behavior == "dirty-root":
                    (root / "unexpected").write_text("dirty", encoding="ascii")
                return result

            try:
                reproduce(root, bad, checked.append)
            except ValueError:
                pass
            else:
                raise AssertionError(behavior)
            (root / "unexpected").unlink(missing_ok=True)
        (root / "untracked").write_text("dirty", encoding="ascii")
        try:
            reproduce(root, builder, checked.append)
        except ValueError:
            pass
        else:
            raise AssertionError("dirty root accepted")
        for name in PACKAGES:
            command = package_command(name)
            assert command[:6] == ["cargo", "package", "--locked", "--offline", "--no-verify", "--all-features"]
            assert command[6:8] == ["-p", name]
            assert command[8:] == [
                argument for override in PACKAGE_PATCHES[name] for argument in ("--config", override)
            ], name
            assert "--allow-dirty" not in command
            assert "publish" not in command
        assert not package_command("cloud-sdk-sanitization")[8:]
        assert len(package_command("cloud-sdk-scaleway")[8:]) == 8
    print("9 candidate reproduction regression groups passed.")


if __name__ == "__main__":
    main()
