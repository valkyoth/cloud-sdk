#!/usr/bin/env python3
"""The live integration test boundary does not exempt other Scaleway files."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
GATE = Path("scripts/validate-modularity-policy.sh")


class ModularityTests(unittest.TestCase):
    def test_only_the_known_operator_sources_can_import_std(self):
        tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for path in (GATE, Path("scripts/check_cratesio_crate_boundary.py"),
                     Path("Cargo.toml"), Path("docs/CRATESIO_API_SCOPE.tsv")):
            (tmp / path).parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(ROOT / path, tmp / path)
        shutil.copytree(ROOT / "crates", tmp / "crates", symlinks=True,
                        ignore=shutil.ignore_patterns("target", ".git"))

        def check():
            return subprocess.run(["sh", GATE, "check"], cwd=tmp, capture_output=True,
                                  text=True, timeout=60)

        initial = check()
        self.assertEqual(initial.returncode, 0, initial.stdout + initial.stderr)
        paths = (
            "src/scaleway_live/runner.rs",
            "src/new_module.rs",
            "tests/scaleway_live.rs",
            "tests/scaleway_live/extra.rs",
            "tests/scaleway_live/catalog/runner.rs",
            "tests/scaleway_live_extra/gate.rs",
            "tests/unrelated.rs",
        )
        for path in paths:
            candidate = tmp / "crates/cloud-sdk-scaleway" / path
            candidate.parent.mkdir(exist_ok=True, parents=True)
            with candidate.open("x", encoding="ascii") as output:
                output.write("use std::io;\n")
        result = check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unguarded std usage", result.stderr)
        for path in paths:
            self.assertIn(f"crates/cloud-sdk-scaleway/{path}:1:use std::io;", result.stdout)


if __name__ == "__main__":
    unittest.main()
