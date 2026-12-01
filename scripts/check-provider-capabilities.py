#!/usr/bin/env python3
"""Validate that provider capability claims remain precise and bounded."""

from __future__ import annotations

from pathlib import Path
import sys


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_README = ROOT / "crates" / "cloud-sdk-hetzner" / "README.md"
HEADER = "| Capability | Current coverage | Release status |"
EXPECTED = (
    ("Request models", "Complete for all 219 non-deprecated operations", "1.1.3"),
    ("Path/query encoding", "Complete for all 219 non-deprecated operations", "1.1.3"),
    (
        "Body serialization",
        "Complete for all 93 non-deprecated operations with request bodies",
        "1.1.3",
    ),
    (
        "Success response models",
        "Complete checked envelopes for all 219 operations; source-complete "
        "ordinary Cloud resources, DNS zones and RRSets, zonefiles, actions, "
        "metrics, composites, pricing, locations, certificates, SSH keys, "
        "Console Inference resources, and Console Storage Boxes, types, snapshots, subaccounts, and "
        "folders; operation-branded typed execution guards decode through "
        "`decode_associated_checked_response`",
        "1.1.3",
    ),
    (
        "Error response models",
        "Complete checked typed API error decoding for all active operations",
        "1.1.3",
    ),
    (
        "End-to-end client",
        "Complete named workflows for all 219 active Cloud, DNS, Security, "
        "Console Storage Box, and Console Inference operations; custom-endpoint execution remains unavailable",
        "1.1.3",
    ),
    (
        "Robot client",
        "Complete typed contracts for all 89 supported Robot operations; 45 read-only "
        "routes execute directly and every state change remains permit-gated",
        "1.1.3",
    ),
    (
        "Server Metadata",
        "Complete strict contracts for all seven canonical credential-free "
        "link-local reads",
        "1.1.3",
    ),
)


def parse_table(text: str) -> tuple[tuple[str, str, str], ...]:
    lines = text.splitlines()
    try:
        start = lines.index(HEADER)
    except ValueError as error:
        raise ValueError("capability table header is missing or changed") from error
    if start + 1 >= len(lines) or lines[start + 1] != "| --- | --- | --- |":
        raise ValueError("capability table separator is missing or changed")

    rows: list[tuple[str, str, str]] = []
    for line in lines[start + 2 :]:
        if not line.startswith("|"):
            break
        cells = tuple(cell.strip() for cell in line.strip("|").split("|"))
        if len(cells) != 3:
            raise ValueError("capability table row has the wrong column count")
        rows.append(cells)
    return tuple(rows)


def validate(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    if "| Hetzner API area | Supported |" in text:
        raise ValueError("ambiguous Supported capability column is forbidden")
    rows = parse_table(text)
    if rows != EXPECTED:
        raise ValueError("capability table differs from the reviewed roadmap contract")


def main() -> int:
    path = Path(sys.argv[1]) if len(sys.argv) == 2 else DEFAULT_README
    if len(sys.argv) > 2:
        print("usage: check-provider-capabilities.py [README]", file=sys.stderr)
        return 2
    try:
        validate(path)
    except (OSError, UnicodeError, ValueError) as error:
        print(f"provider capabilities: {error}", file=sys.stderr)
        return 1
    print("Provider capability claims match the reviewed roadmap contract.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
