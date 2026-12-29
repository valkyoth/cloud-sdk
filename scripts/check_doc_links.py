#!/usr/bin/env python3
"""Validate repository-local links without fetching external resources."""

from __future__ import annotations

import argparse
from collections.abc import Iterator
from functools import cache
import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit

MARKDOWN_LINK = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
HTML_LINK = re.compile(r"(?:href|src)=[\"']([^\"']+)[\"']")
FENCE = re.compile(r"^\s*(```|~~~)")
MAIN_LINKS = (
    "https://github.com/valkyoth/cloud-sdk/blob/main/",
    "https://github.com/valkyoth/cloud-sdk/tree/main/",
    "https://raw.githubusercontent.com/valkyoth/cloud-sdk/main/",
)


def documentation_files(root: Path) -> list[Path]:
    files = [
        root / name
        for name in ("README.md", "CHANGELOG.md", "CONTRIBUTING.md", "SECURITY.md")
    ]
    files.extend((root / "docs").glob("*.md"))
    files.extend((root / "release-notes").glob("*.md"))
    files.extend((root / "security").glob("**/*.md"))
    files.extend((root / "crates").glob("*/README.md"))
    return sorted({path for path in files if path.is_file()})


def prose(path: Path) -> Iterator[str]:
    fenced = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if FENCE.match(line):
            fenced = not fenced
            continue
        if fenced:
            continue
        yield line


def destinations(path: Path) -> Iterator[str]:
    for line in prose(path):
        yield from (match.group(1) for match in MARKDOWN_LINK.finditer(line))
        yield from (match.group(1) for match in HTML_LINK.finditer(line))


@cache
def headings(path: Path) -> set[str]:
    """GitHub-style anchors for the ATX headings used in our guides."""
    seen = set()
    counts = {}
    for line in prose(path):
        heading = re.match(r"^ {0,3}#{1,6}\s+(.+)", line)
        if not heading:
            continue
        title = heading.group(1).strip().lower()
        base = re.sub(r"[^\w -]", "", title).replace(" ", "-")
        key = base
        while key in seen:
            counts[base] = counts.get(base, 0) + 1
            key = f"{base}-{counts[base]}"
        seen.add(key)
    return seen


def normalized_destination(raw: str) -> str:
    value = raw.strip()
    if value.startswith("<") and value.endswith(">"):
        return value[1:-1]
    if " " in value:
        return value.split(" ", 1)[0]
    return value


def local_target(root: Path, source: Path, raw: str) -> Path | None:
    destination = normalized_destination(raw)
    # Published README links need absolute URLs. Only map the current tree,
    # never historical tags, pinned commits or another project's files.
    for prefix in MAIN_LINKS:
        if destination.startswith(prefix):
            destination = "/" + destination.removeprefix(prefix)
            break
    if destination.startswith("#"):
        return source
    parsed = urlsplit(destination)
    if parsed.scheme or parsed.netloc or not parsed.path:
        return None
    relative = Path(unquote(parsed.path))
    candidate = root / str(relative).lstrip("/") if relative.is_absolute() else source.parent / relative
    target = candidate.resolve()
    try:
        target.relative_to(root)
    except ValueError as error:
        raise ValueError("local link escapes repository root") from error
    return target


def check(root: Path) -> list[str]:
    headings.cache_clear()
    failures: list[str] = []
    for source in documentation_files(root):
        for destination in destinations(source):
            try:
                target = local_target(root, source, destination)
            except ValueError as error:
                failures.append(f"invalid local link: {source.relative_to(root)} -> {destination}: {error}")
                continue
            if target is not None and not target.exists():
                failures.append(
                    f"missing local link target: {source.relative_to(root)} -> {destination}"
                )
            elif target and target.is_file() and target.suffix == ".md":
                fragment = unquote(urlsplit(normalized_destination(destination)).fragment)
                if fragment and fragment not in headings(target):
                    failures.append(
                        f"missing heading: {source.relative_to(root)} -> {destination}"
                    )
    return failures


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    arguments = parser.parse_args()
    root = arguments.root.resolve()
    failures = check(root)
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
