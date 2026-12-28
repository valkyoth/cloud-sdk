"""Enforce the repository's line limit on checked-in and new source files."""

import os
from pathlib import Path
import subprocess
import sys


LIMIT = 500


def main() -> int:
    # Include new, untracked source but not ignored Cargo build products.
    paths = subprocess.check_output([
        "git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
        "--", "*.rs", "*.sh", "*.py",
    ])
    status = 0
    for raw in paths.split(b"\0"):
        if not raw:
            continue
        path = Path(os.fsdecode(raw))
        if path.is_symlink() or not path.is_file():
            print(f"file length policy: expected a regular file: {path!s}", file=sys.stderr)
            status = 1
            continue
        with path.open(encoding="utf-8") as source:
            lines = sum(1 for _ in source)
        if lines > LIMIT:
            print(f"file length policy: {path} has {lines} lines; limit is {LIMIT}",
                  file=sys.stderr)
            status = 1
    return status


if __name__ == "__main__":
    raise SystemExit(main())
