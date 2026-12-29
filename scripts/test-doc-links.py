#!/usr/bin/env python3
"""Regression tests for the local documentation-link gate."""

from __future__ import annotations

import subprocess
import tempfile
from pathlib import Path

CHECKER = Path(__file__).with_name("check_doc_links.py")


def run(root: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["python3", str(CHECKER), "--root", str(root)],
        check=False,
        capture_output=True,
        text=True,
    )


def write(path: Path, value: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(value, encoding="utf-8")


def main() -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        write(root / "docs" / "guide.md", "# Guide\n## Section\n## Section\n## `v1.2.0`\n")
        write(
            root / "README.md",
            "[guide](docs/guide.md#section) [external](https://example.com/x)\n",
        )
        result = run(root)
        assert result.returncode == 0, result.stderr

        project = "https://github.com/valkyoth/cloud-sdk"
        image = "https://raw.githubusercontent.com/valkyoth/cloud-sdk/main/banner.webp"
        write(root / "banner.webp", "fixture")
        write(root / "README.md",
              f"# Local Page\n[local](#local-page) [folder]({project}/tree/main/docs)\n"
              f"[duplicate]({project}/blob/main/docs/guide.md#section-1)\n"
              f"[tag]({project}/blob/v1.0.0/old.md) [version](docs/guide.md#v120)\n"
              f'<img src="{image}">\n')
        result = run(root)
        assert result.returncode == 0, result.stderr
        for bad in (f"{project}/blob/main/docs/missing.md", f"{project}/tree/main/gone",
                    f"{project}/blob/main/docs/guide.md#other", f"{image}.missing",
                    "docs/guide.md#section-2", "#missing", "docs/guide.md#example"):
            write(root / "README.md", f"[bad]({bad})\n```md\n# Missing\n```\n")
            result = run(root)
            assert result.returncode == 1 and bad in result.stderr, result

        write(root / "README.md", "[valid](docs/guide.md) [missing](docs/no.md)\n")
        result = run(root)
        assert result.returncode == 1, result
        assert "docs/no.md" in result.stderr, result.stderr

        write(root / "README.md", "[escape](../outside.md)\n")
        result = run(root)
        assert result.returncode == 1, result
        assert "escapes repository root" in result.stderr, result.stderr

        write(root / "README.md", "```md\n[fixture](missing.md)\n```\n")
        result = run(root)
        assert result.returncode == 0, result.stderr


if __name__ == "__main__":
    main()
