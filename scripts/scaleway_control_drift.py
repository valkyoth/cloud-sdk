#!/usr/bin/env python3
"""Compare Scaleway public control-plane evidence without accepting or updating locks."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
from decimal import InvalidOperation
import hashlib
from pathlib import Path
import subprocess
import sys
import time
import zlib

from check_scaleway_inventory import (
    DIRECTORY, MAX_SOURCES, Sources, build_parser, observe, qualify, unresolved,
)
from provider_drift_model import canonical_bytes, read_bounded_bytes
from scaleway_control_report import Profile, Review, schema_id
from scaleway_control_sdk import SDK_REF, SDK_RELEASES, observe_sdk, timestamp, tree_profile
from scaleway_discovery import INDEX, discover, index_sources
from scaleway_inventory import OWNERS, load_json
from scaleway_source_fetch import InventoryError, MAX_SOURCE, SDK_REVISION, SDK_TREE

MANIFEST = "control-observation.json"
FORMAT = "scaleway-control-observation/v1"
BILLING = (f"https://raw.githubusercontent.com/scaleway/scaleway-sdk-go/{SDK_REVISION}"
           "/api/billing/v2/billing_sdk.go")
ERRORS = (OSError, ValueError, TypeError, KeyError, RecursionError, InvalidOperation,
          EOFError, OverflowError, zlib.error, subprocess.SubprocessError)


def checked_records(document: dict) -> list:
    """Check record types as well as equality; bool is not a byte count."""
    if not isinstance(document, dict) or not isinstance(document.get("sources"), list):
        raise InventoryError("invalid source manifest")
    records = document["sources"]
    if not 1 <= len(records) <= MAX_SOURCES:
        raise InventoryError("invalid source count")
    for record in records:
        if (not isinstance(record, dict) or type(record.get("size_bytes")) is not int
                or not 1 <= record["size_bytes"] <= MAX_SOURCE):
            raise InventoryError("invalid source record")
    timestamp(document["observed_at"])
    return records


class LockedSources(Sources):
    """Retain the bounded bytes already authenticated by C1, not a second read."""

    def __init__(self, path: Path):
        super().__init__(path)
        self.raw = {}

    def get(self, url, expected=None):
        data = super().get(url, expected)
        self.raw[url] = data
        return data


class Candidate:
    """One C1 source budget for catalog, schemas, SDK refs, trees and release notes."""

    def __init__(self, *, compare: Path | None = None, capture: Path | None = None):
        if compare and capture:
            raise InventoryError("conflicting observation modes")
        self.capture = capture
        self.pending = None
        self.stage = "source plan"
        if compare:
            manifest = load_json(read_bounded_bytes(compare / MANIFEST, "observation", MAX_SOURCE))
            if (not isinstance(manifest, dict) or manifest.get("format") != FORMAT
                    or set(manifest) != {"format", "observed_at", "sources"}):
                raise InventoryError("invalid observation format")
            self.pending = iter(checked_records(manifest))
        if capture:
            if (DIRECTORY.parent.resolve() in capture.resolve().parents
                    or capture.resolve() == DIRECTORY.parent.resolve()):
                raise InventoryError("capture must be separate from accepted evidence")
            capture.mkdir(mode=0o700)
        self.sources = Sources(compare or capture or DIRECTORY, capture=bool(capture), live=not compare)

    def get(self, url: str) -> bytes:
        self.stage = {
            INDEX: "API index", SDK_TREE: "pinned SDK tree", BILLING: "pinned Billing source",
            SDK_REF: "SDK main reference", SDK_RELEASES: "SDK release changelog",
        }.get(url, "documentation bundle" if url.endswith(".js") else "current SDK tree")
        if url.endswith("/schema.yml"):
            self.stage = "schema " + url.removeprefix(INDEX)[:160]
        expected = None
        if self.pending is not None:
            expected = next(self.pending, None)
            if expected is None or expected.get("url") != url:
                raise InventoryError("incomplete or reordered observation")
        return self.sources.get(url, expected)

    def finish(self):
        if self.pending is not None and next(self.pending, None) is not None:
            raise InventoryError("unexpected extra observation records")
        if time.monotonic() - self.sources.started > 1800:
            raise InventoryError("observation deadline exceeded")
        if self.capture:
            document = {"format": FORMAT, "observed_at": datetime.now(timezone.utc).isoformat(),
                        "sources": self.sources.records}
            checked_records(document)
            with (self.capture / MANIFEST).open("xb") as handle:
                handle.write(canonical_bytes(document) + b"\n")


def documentation(get) -> tuple[Profile, list[dict], str]:
    """Project a preview with no admission, owner assignment or skip-on-error."""
    index = get(INDEX)
    bundle_url, links, build = index_sources(index)
    bundle = get(bundle_url)
    catalog = discover(bundle, links)
    result = Profile(hashlib.sha256(index).hexdigest())
    result.catalog(catalog, build, index, record(bundle_url, bundle))
    for entry in catalog:
        if "href" in entry:
            continue
        url = INDEX.removesuffix("/api") + schema_id(entry) + "/schema.yml"
        raw = get(url)
        result.schema(entry, raw, record(url, raw))
    if not result.schemas:
        raise InventoryError("catalog has no control-plane schemas")
    return result, catalog, build


def record(url: str, raw: bytes) -> dict:
    return {"url": url, "sha256": hashlib.sha256(raw).hexdigest(), "size_bytes": len(raw)}


def baseline(directory: Path = DIRECTORY) -> tuple[dict, Profile, Profile]:
    """Rebuild the exact C1 inventory before deriving either comparison model."""
    raw = read_bounded_bytes(directory / "inventory.json", "inventory", MAX_SOURCE)
    inventory = load_json(raw)
    sources = LockedSources(directory)
    rebuilt = observe(sources, checked_records(inventory))
    rebuilt["observed_at"] = inventory["observed_at"]
    if canonical_bytes(rebuilt) != canonical_bytes(inventory):
        raise InventoryError("inventory differs from source-derived evidence")
    approval = (load_json(read_bounded_bytes(directory / "followups.json", "follow-ups", MAX_SOURCE))
                if unresolved(inventory) else {})
    qualify(inventory, raw, approval)
    docs, entries, _ = documentation(sources.raw.__getitem__)
    pinned = load_json(sources.raw[SDK_TREE])
    sdk = tree_profile(docs.index_sha256, pinned, SDK_REVISION, entries)
    sdk.evidence("sdk-tree", record(SDK_TREE, sources.raw[SDK_TREE]))
    sdk.evidence("billing", record(BILLING, sources.raw[BILLING]))
    docs.document(lock=True)
    sdk.document(lock=True)
    return inventory, docs, sdk


def compare_candidate(candidate: Candidate, inventory: dict, docs: Profile, sdk: Profile) -> int:
    """Compare independently; partial results must never appear to be complete."""
    review = Review()
    entries = inventory["entries"]
    failed = False
    drift = False
    try:
        current, catalog, build = documentation(candidate.get)
        candidate.stage = "documentation comparison"
        changes = review.compare(docs, current)["changes"]
        drift = bool(changes)
        review.append(f"Documentation: {inventory['documentation_build']} -> {build}; "
                      f"{len(current.schemas)} schemas, {len(current.contracts['operations'])} "
                      f"operations, {len(changes)} differences")
        for family in sorted({item["family"] for item in catalog} - OWNERS.keys()):
            review.append("Unassigned family (review required): " + family)
            drift = True
        entries = catalog
    except ERRORS:
        failed = True
        print(f"Scaleway control: incomplete at {candidate.stage}; "
              "SDK comparison uses the locked catalog only.", file=sys.stderr)
    try:
        tree_bytes = candidate.get(SDK_TREE)
        pinned = load_json(tree_bytes)
        tree_profile(docs.index_sha256, pinned, SDK_REVISION, entries)
        billing = candidate.get(BILLING)
        if b"Package billing" not in billing or b"/billing/v2/" not in billing:
            raise InventoryError("unexpected Billing evidence")
        current_sdk = observe_sdk(candidate.get, inventory, pinned, entries)
        current_sdk.evidence("sdk-tree", record(SDK_TREE, tree_bytes))
        current_sdk.evidence("billing", record(BILLING, billing))
        candidate.stage = "SDK comparison"
        changes = review.compare(sdk, current_sdk)["changes"]
        drift |= bool(changes)
        review.append(f"Official SDK: {len(changes)} differences relative to {SDK_REVISION}")
    except ERRORS:
        failed = True
        print(f"Scaleway control: incomplete at {candidate.stage}.", file=sys.stderr)
    for line in review.lines:
        print(line)
    if failed:
        return 2
    candidate.finish()
    remaining = unresolved(inventory)
    if remaining:
        print(f"Review required: {len(remaining)} unresolved baseline candidates; "
              "no checkpoint allowance applied to the observation.")
    return 1 if drift or remaining else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fetch", action="store_true", help="observe current public sources")
    mode.add_argument("--compare", type=Path, metavar="DIR", help="replay an observation offline")
    parser.add_argument("--capture", type=Path, metavar="NEW_DIR", help="retain --fetch evidence")
    args = parser.parse_args(argv)
    if args.capture and not args.fetch:
        parser.error("--capture requires --fetch")
    stage = "verified C1 baseline"
    try:
        build_parser()
        inventory, docs, sdk = baseline()
        print(f"Scaleway control: verified {len(inventory['sources'])} sources, "
              f"{len(docs.schemas)} schemas, {len(docs.contracts['operations'])} operations, "
              f"{len(unresolved(inventory))} unresolved (checkpoint only).", flush=True)
        if not (args.fetch or args.compare):
            return 0
        stage = "candidate plan or completion"
        current = Candidate(compare=args.compare, capture=args.capture)
        return compare_candidate(current, inventory, docs, sdk)
    except ERRORS:
        print(f"Scaleway control: invalid or incomplete {stage}.", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
