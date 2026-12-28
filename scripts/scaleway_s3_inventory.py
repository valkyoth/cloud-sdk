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
INVENTORY = ROOT / "provider-drift/scaleway/protocols/inventory.json"
MODES = ("blocking", "send", "local")
PINS = {
    "s3-api-support.mdx": "8b226675dabe8e3610478c8395a8e3bf94bdba6126076086ef0efb296624cea3",
    "bucket-operations.mdx": "01af2826283f5681fea15f81acfa14319621f49ea877152f317232001c5f6885",
    "object-operations.mdx": "463eff9fd6f4547719877eae05dc52c5730bd3daa3f6f88af2620c67b67fb922",
    "multipart-uploads.mdx": "b4a31f09f213725627d9cc718bd9be7dbf3fb629f8afb70e29bc9ea38413085a",
    "aws4-signature.mdx": "85e80e01e68116cda0f5437ef3ed9b9191ec0742e8330f9bd38353b7d790b114",
    "service-2.json": "958daa02a59b136585ca9f94def779891067ccfc966e2af4e75de1d44059c8f6",
}
ROWS = re.compile(
    r'^    (\w+), "([^"]+)", (\w+), "([^"]+)", (2[4-7]), "(\w+)",\n'
    r'        "(s3/2006-03-01/[^"]+)", "([0-9a-f]{64})";$', re.MULTILINE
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


def execution_links(inventory=INVENTORY, contracts=None):
    """Return check_scaleway_coverage.verify_links evidence from checked Rust code.

    Never synthesize evidence from the source ledger. Compare the pinned Rust
    digests, routes and owners with it, including the four excluded entries.
    Run the isolated every_supported_contract_executes Rust test alongside this.
    """
    path = Path(inventory)
    if contracts is None:
        contracts = path.parent.parent / "contracts.jsonl"
    ledger = {}
    with Path(contracts).open(encoding="utf-8") as lines:
        for line in lines:
            row = json.loads(line)
            key = row["id"]
            if key.startswith("s3/"):
                require(key not in ledger, f"duplicate ledger ID: {key}")
                ledger[key] = row
    inventory = json.loads(path.read_bytes())
    product = inventory["products"]["s3"]
    require(product["auth"] == "s3-sigv4" and product["authority"] == "s3.{region}.scw.cloud",
            "S3 audience drift")
    docs = verify_sources(inventory, path.parent / "sources")
    model = json.loads(docs["service-2.json"])
    table = docs["s3-api-support.mdx"].decode().splitlines()
    expected = []
    seen = set()
    for row in product["actions"]:
        name, standard, owner = row["name"], row["standard"], row["owner"]
        key = f"s3/2006-03-01/{standard}"
        require(key in ledger and key not in seen, f"missing or duplicate S3 ID: {key}")
        seen.add(key)
        contract = ledger[key]
        require((contract["disposition"], contract["owner"], contract["method"], contract["path"],
                 contract["authority"], contract["auth"]) ==
                (row["status"], owner, row["method"], row["uri"],
                 product["authority"], product["auth"]), f"{name}: ledger drift")
        require(name in table[row["line"] - 1], f"{name}: support row drift")
        if row["status"] != "supported":
            require(owner is None and not contract["required_modes"], f"{name}: excluded action")
            continue
        if standard in FORMS:
            identifier, method, uri = FORMS[standard]
        else:
            identifier = standard
            operation = model["operations"][standard]
            method, uri = operation["http"]["method"], operation["http"]["requestUri"]
        require((row["method"], row["uri"]) == (method, uri), f"{name}: wire drift")
        require(contract["required_modes"] == list(MODES), f"{name}: mode drift")
        expected.append((identifier, name, method, uri, owner, key, contract["contract_sha256"]))
    require(len(seen) == 61 and seen == ledger.keys(), "unexpected S3 ledger membership")
    rows = ROWS.findall((STORAGE / "action.rs").read_text())
    actual = [(i, n, m.upper(), u, int(o), k, d) for i, n, m, u, o, _, k, d in rows]
    require(actual == expected, "S3 dispatch or pinned contract digests diverge from C2/C4")
    for column in (0, 5, 6, 7):
        require(len({r[column] for r in rows}) == 57, "non-unique or missing operation ID")
    counts = Counter(row[4] for row in actual)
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
        missing = {r[0] for r in actual if r[4] == checkpoint} - used
        require(not missing, f"C{checkpoint} missing fixture actions: {sorted(missing)}")
    return {key: {"owner": owner, "contract_sha256": digest, "modes": list(MODES)}
            for _, _, _, _, owner, key, digest in actual}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", type=Path, default=INVENTORY)
    parser.add_argument("--contracts", type=Path)
    parser.add_argument("--links", action="store_true", help="emit execution evidence as JSON")
    args = parser.parse_args()
    links = execution_links(args.inventory, args.contracts)
    if args.links:
        print(json.dumps(links, sort_keys=True, separators=(",", ":")))
    else:
        print("S3: 6 pinned sources, 57 execution links, 4 exclusions, 3 modes")
