#!/usr/bin/env python3
"""Offline S3 implementation gate. Run after the protocol inventory gate."""

import argparse
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
STORAGE = ROOT / "crates/cloud-sdk-scaleway/src/storage"
PINS = {
    "s3-api-support.mdx": "8b226675dabe8e3610478c8395a8e3bf94bdba6126076086ef0efb296624cea3",
    "bucket-operations.mdx": "01af2826283f5681fea15f81acfa14319621f49ea877152f317232001c5f6885",
    "object-operations.mdx": "463eff9fd6f4547719877eae05dc52c5730bd3daa3f6f88af2620c67b67fb922",
    "multipart-uploads.mdx": "b4a31f09f213725627d9cc718bd9be7dbf3fb629f8afb70e29bc9ea38413085a",
    "aws4-signature.mdx": "85e80e01e68116cda0f5437ef3ed9b9191ec0742e8330f9bd38353b7d790b114",
    "service-2.json": "958daa02a59b136585ca9f94def779891067ccfc966e2af4e75de1d44059c8f6",
}
ROWS = re.compile(
    r'^\s+(\w+), "([^"]+)", (\w+), "([^"]+)", (2[4-7]), "(\w+)";$', re.MULTILINE
)
FORMS = {
    "OPTIONS object": ("OptionsObject", "OPTIONS", "/{Bucket}/{Key+}"),
    "POST object": ("PostObject", "POST", "/{Bucket}"),
}


def require(valid, message):
    if not valid:
        raise SystemExit(message)


def verify_sources(inventory, directory):
    documents = {}
    for name, digest in PINS.items():
        matches = [s for s in inventory["sources"] if s["sha256"] == digest]
        require(len(matches) == 1 and matches[0]["url"].endswith("/" + name),
                f"{name}: source revision drift")
        size = matches[0]["size_bytes"]
        require(0 < size <= 2_000_000, "source budget")
        with gzip.open(directory / f"{digest}.gz", "rb") as stream:
            body = stream.read(size + 1)
        require(len(body) == size and hashlib.sha256(body).hexdigest() == digest,
                f"{name}: invalid source snapshot")
        documents[name] = body
    return documents


def check(path):
    inventory = json.loads(path.read_bytes())
    product = inventory["products"]["s3"]
    require(product["auth"] == "s3-sigv4" and product["authority"] == "s3.{region}.scw.cloud",
            "S3 audience drift")
    docs = verify_sources(inventory, path.parent / "sources")
    model = json.loads(docs["service-2.json"])
    table = docs["s3-api-support.mdx"].decode().splitlines()
    expected = []
    for row in product["actions"]:
        name, standard, owner = row["name"], row["standard"], row["owner"]
        require(name in table[row["line"] - 1], f"{name}: support row drift")
        if row["status"] != "supported":
            require(owner is None, f"{name}: unapproved action assigned")
            continue
        if standard in FORMS:
            identifier, method, uri = FORMS[standard]
        else:
            identifier = standard
            operation = model["operations"][standard]
            method, uri = operation["http"]["method"], operation["http"]["requestUri"]
        require((row["method"], row["uri"]) == (method, uri), f"{name}: wire drift")
        expected.append((identifier, name, method, uri, owner))
    rows = ROWS.findall((STORAGE / "action.rs").read_text())
    actual = [(i, n, m.upper(), u, int(o)) for i, n, m, u, o, _ in rows]
    require(actual == expected, "S3 dispatch diverges from C2 inventory")
    require(len({r[-1] for r in rows}) == len({r[0] for r in rows}) == 57,
            "non-unique or missing operation ID")
    counts = Counter(row[-1] for row in actual)
    require(counts == {24: 16, 25: 15, 26: 6, 27: 20}, "S3 assignment drift")
    suites = {
        24: ["buckets"],
        25: ["objects", "pages", "transfers"],
        26: ["multipart"],
        27: ["access", "access/lock", "policy"],
    }
    for checkpoint, files in suites.items():
        tests = "\n".join((STORAGE / "tests" / f"{stem}.rs").read_text() for stem in files)
        used = set(re.findall(r"Action::(\w+)\b", tests))
        missing = {identifier for identifier, *_, c in actual if c == checkpoint} - used
        require(not missing, f"C{checkpoint} missing fixture actions: {sorted(missing)}")
    print("S3: verified 6 pinned sources, 55 standard actions and 2 form/preflight actions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", type=Path,
                        default=ROOT / "provider-drift/scaleway/protocols/inventory.json")
    check(parser.parse_args().inventory)
