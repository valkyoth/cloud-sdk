#!/usr/bin/env python3
"""Check Scaleway ingestion and Remote Read evidence; only --fetch reads upstream bytes."""

from __future__ import annotations

import argparse
import hashlib
from pathlib import Path
import re
import sys
import time
from urllib.parse import urlsplit

from provider_drift_model import SHA256, read_bounded_bytes
from scaleway_codec_sources import CODEC_URLS, INGESTION, REMOTE_READ, Pin, admitted
from scaleway_source_fetch import InventoryError, approved_url, fetch

DOCS = Path(__file__).resolve().parents[1] / "docs"
TABLES = (
    ("SCALEWAY_INGESTION.md", INGESTION, 30),
    ("SCALEWAY_REMOTE_READ.md", REMOTE_READ, 3),
)
HEADER = "| Reference | SHA-256 |\n| --- | --- |\n"
MAX_DOCUMENT = 64 * 1024
MAX_FILE = 64 * 1024
MAX_TOTAL = 1024 * 1024
DEADLINE = 120
PER_FILE = 15

# These are reserved Markdown markers, not an origin check. Even a bare
# mention of a locked raw host outside the final table is ambiguous. Only
# the independent admitted()/approved_url() checks can authorize a fetch.
RAW_HOSTS = {urlsplit(url).netloc for url in CODEC_URLS}
MISPLACED_EVIDENCE = re.compile(
    r"^[ \t]*\|[ \t]*\[|[a-f0-9]{64}|" + "|".join(map(re.escape, sorted(RAW_HOSTS))),
    re.IGNORECASE | re.MULTILINE,
)


def _check_table(name: str, pins: tuple[Pin, ...]) -> None:
    """Compare a closed projection, never parse a download target from Markdown."""
    doc = read_bounded_bytes(DOCS / name, name, MAX_DOCUMENT).decode("utf-8")
    before, found, rows = doc.replace("\r\n", "\n").partition("\n" + HEADER)
    if (not found or before.split("\n").count("## Evidence pins") != 1
            or MISPLACED_EVIDENCE.search(before)):
        raise InventoryError(f"{name}: missing or ambiguous codec evidence table")
    # The table is the last block. Do not silently skip unknown or malformed lines.
    lines = rows.removesuffix("\n").split("\n")
    if len(lines) != len(pins):
        raise InventoryError(f"{name}: expected {len(pins)} pins, found {len(lines)}")
    for number, (line, pin) in enumerate(zip(lines, pins, strict=True), 1):
        if line != f"| [{pin.label}]({pin.url}) | `{pin.sha256}` |":
            raise InventoryError(f"{name}: stale or malformed pin {number} ({pin.label})")


def verify() -> None:
    """Validate both documents and the fixed policy before any source is fetched."""
    urls: set[str] = set()
    labels: set[str] = set()
    size = 0
    for name, pins, count in TABLES:
        if len(pins) != count:
            raise InventoryError(f"{name}: incomplete or expanded codec policy")
        for pin in pins:
            if not admitted(pin.url):
                raise InventoryError(f"{name}: unapproved codec target")
            approved_url(pin.url)
            if pin.url in urls or pin.label in labels:
                raise InventoryError(f"{name}: duplicate codec source")
            if (not SHA256.fullmatch(pin.sha256) or type(pin.size_bytes) is not int
                    or not 0 < pin.size_bytes <= MAX_FILE):
                raise InventoryError(f"{name}: invalid codec size or digest")
            urls.add(pin.url)
            labels.add(pin.label)
            size += pin.size_bytes
        _check_table(name, pins)
    if urls != CODEC_URLS or size > MAX_TOTAL:
        raise InventoryError("codec evidence set or byte budget mismatch")
    print(f"Scaleway codec pins: {len(urls)} references agree with the lock; "
          "offline verification does not establish freshness.", flush=True)


def live() -> int:
    """Compare original bytes only. No documents, candidate files or locks are written."""
    deadline = time.monotonic() + DEADLINE
    total = changed = observed = 0
    sources = (pin for _, group, _ in TABLES for pin in group)
    for pin in sources:
        if not admitted(pin.url):
            raise InventoryError("unapproved codec target")
        budget = min(MAX_FILE, MAX_TOTAL - total)
        remaining = deadline - time.monotonic()
        if remaining <= 0 or budget <= 0:
            raise InventoryError("codec comparison deadline or aggregate byte limit exceeded")
        try:
            raw = fetch(pin.url, budget, timeout=min(PER_FILE, remaining))
        except (OSError, ValueError):
            raise InventoryError(f"codec retrieval incomplete: {pin.label}") from None
        if not 0 < len(raw) <= budget or time.monotonic() >= deadline:
            raise InventoryError(f"invalid codec response length or deadline: {pin.label}")
        total += len(raw)
        digest = hashlib.sha256(raw).hexdigest()
        observed += 1
        if len(raw) != pin.size_bytes or digest != pin.sha256:
            changed += 1
            print(f"Codec evidence changed: {pin.label} ({pin.url})\n"
                  f"  expected {pin.size_bytes} bytes SHA-256 {pin.sha256}\n"
                  f"  observed {len(raw)} bytes SHA-256 {digest}")
    print(f"Scaleway codec evidence: {observed} public files, {total} bytes, {changed} changed")
    return int(changed != 0)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--fetch", action="store_true", help="compare pinned public files without writes")
    args = parser.parse_args(argv)
    try:
        verify()
        return live() if args.fetch else 0
    except (OSError, ValueError, TypeError) as error:
        print(f"Scaleway codec evidence incomplete: {ascii(str(error))[:300]}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
