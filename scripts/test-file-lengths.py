#!/usr/bin/env python3
"""Check file-length policy across paths and language boundaries."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


SCRIPTS = Path(__file__).resolve().parent


class FileLengthTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (self.root / "scripts").mkdir()
        for name in ("validate-file-lengths.sh", "check_file_lengths.py"):
            shutil.copyfile(SCRIPTS / name, self.root / "scripts" / name)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)

    def check(self):
        return subprocess.run(
            ["sh", "scripts/validate-file-lengths.sh"], cwd=self.root,
            capture_output=True, text=True, timeout=10,
        )

    def test_limit_at_500_and_501_across_boundaries(self):
        names = ("scripts/a b.py", "tools/example/src/main.rs", "tests/setup.sh",
                 "crates/sdk/src/generated/part.rs", "fuzz/tests/check.rs",
                 "provider-probes/example/probe.py")
        for name in names:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"#\r\n" * 500)
        (self.root / "docs.md").write_bytes(b"x\n" * 501)
        (self.root / ".gitignore").write_text("/target/\n", encoding="ascii")
        (self.root / "target").mkdir()
        (self.root / "target/config.rs").write_bytes(b"x\n" * 501)
        subprocess.run(["git", "add", "tools"], cwd=self.root, check=True)
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in names:
            (self.root / name).write_bytes(b"#\n" * 500 + b"#")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        for name in names:
            self.assertIn(f"{name} has 501 lines; limit is 500", result.stderr)
        self.assertNotIn("target/config.rs", result.stderr)

    def test_non_regular_sources_fail(self):
        source = self.root / "linked.rs"
        source.symlink_to("missing.rs")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected a regular file: linked.rs", result.stderr)


if __name__ == "__main__":
    unittest.main()
