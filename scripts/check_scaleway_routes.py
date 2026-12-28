#!/usr/bin/env python3
"""Generate and execute the offline Scaleway endpoint contract from locked evidence."""

from __future__ import annotations

import argparse
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from check_scaleway_inventory import DIRECTORY, MAX_SOURCES, Sources, build_parser
from scaleway_discovery import INDEX
from scaleway_inventory import METHODS, ROOT, load_json, parse_schema
from scaleway_scope import reviewed
from scaleway_path import validate_operation_path
from scaleway_source_fetch import InventoryError, MAX_SOURCE

UUID = "11111111-1111-4111-8111-111111111111"
AI = "/api/generative-apis"
MNQ_PROTOCOLS = "/mnq/v1beta1/regions/{region}/protocols"
MAX_FIXTURES = 8 * 1024 * 1024


class ResourceTable(HTMLParser):
    """Read the rendered SRN table, not prose examples or page scripts."""

    def __init__(self) -> None:
        super().__init__()
        self.row: list[str] = []
        self.in_cell = False
        self.in_table = False
        self.templates: list[str] = []

    def handle_starttag(self, tag: str, attrs: list) -> None:
        if tag == "tr":
            self.row = []
        if tag in {"th", "td"}:
            self.in_cell = True
            self.row.append("")

    def handle_data(self, data: str) -> None:
        if self.in_cell:
            self.row[-1] += data

    def handle_endtag(self, tag: str) -> None:
        if tag in {"th", "td"}:
            self.in_cell = False
        if tag == "table":
            self.in_table = False
        if tag == "tr":
            if self.in_table:
                if len(self.row) != 2 or not self.row[0] or not self.row[1].startswith("srn://"):
                    raise InventoryError("unexpected SRN row")
                self.templates.append(self.row[1])
            elif self.row == ["Resource type", "SRN"]:
                self.in_table = True


def resource_cases(index: bytes) -> list[str]:
    table = ResourceTable()
    table.feed(index.decode("utf-8"))
    table.close()
    if len(set(table.templates)) != len(table.templates) or len(table.templates) != 157:
        raise InventoryError("missing, duplicate or unreviewed SRN templates")
    substitutions = {
        "PARTITION": "scw.eu", "REGION": "fr-par", "ZONE": "fr-par-1",
        "REVISION": "5", "NAME": "example", "USERNAME": "user", "TYPE": "type-1",
        "VERSION": "1.0", "DOMAIN": "example.org", "DNS-ZONE": "example.org",
        "ACCESS-KEY": "example-id", "JTI": "example-token-id",
        "RESOURCE-ID": UUID, "DEPLOYMENT-ID": UUID, "SECRET-ID": UUID, "PROJECT-ID": UUID,
    }
    return [
        "srn " + re.sub(r"[A-Z][A-Z-]*", lambda m: substitutions[m[0]], template)
        for template in table.templates
    ]


def locations(path: str, item: dict, operation: dict) -> list[str]:
    parameters = item.get("parameters", []) + operation.get("parameters", [])
    local = [p for p in parameters if p.get("in") == "path" and p["name"] in {"zone", "region"}]
    if not local and "{region}" not in path and "{zone}" not in path:
        return ["global"]
    if len(local) != 1:
        raise InventoryError(f"missing or ambiguous path locality: {path}")
    parameter = local[0]
    name = parameter["name"]
    if parameter.get("required") is not True or path.split("/")[3:5] != [name + "s", "{" + name + "}"]:
        raise InventoryError(f"unexpected path locality: {path}")
    choices = parameter["schema"].get("enum")
    # Console helper omits the enum. The reviewed ceiling is the MNQ pair.
    if path == MNQ_PROTOCOLS and choices is None:
        return ["fr-par", "nl-ams"]
    # Unlisted read, constrained by the VPC v2 API.Regions() set.
    if path == "/vpc/v2/regions/{region}/routes-with-nexthop" and choices is None:
        return ["fr-par", "it-mil", "nl-ams", "pl-waw"]
    suffix = r"-[1-9][0-9]*" if name == "zone" else ""
    if (not isinstance(choices, list) or not 1 <= len(choices) <= 64
            or len(choices) != len(set(choices))
            or not all(re.fullmatch(r"[a-z]{2}-[a-z]{3}" + suffix, code) for code in choices)):
        raise InventoryError(f"unreviewed locality enum: {path}")
    return choices


def routes(entry: dict, schema: dict, catalog: dict, emit) -> None:
    ai = entry["route"] == AI
    authority = "https://api.scaleway.ai" if ai else "https://api.scaleway.com"
    if schema["servers"] != [{"url": authority}] or schema["info"]["version"] != entry["version"]:
        raise InventoryError(f"unreviewed authority or version: {entry['route']}")
    observed = []
    for path, item in sorted(schema["paths"].items()):
        validate_operation_path(path)
        for method, operation in sorted(item.items()):
            if method not in METHODS:
                continue
            if "servers" in item or "servers" in operation:
                raise InventoryError("unreviewed path or operation server override")
            observed.append((method.upper(), path, operation["operationId"]))
            for code in locations(path, item, operation):
                concrete = path.replace("{zone}", code).replace("{region}", code)
                target = re.sub(r"\{[A-Za-z_][A-Za-z0-9_]*\}", UUID, concrete)
                if ai:
                    mode = "project" if path.startswith("/{project_id}/") else "default"
                    emit(f"ai {mode} {target}")
                    continue
                service, version = path.split("/")[1:3]
                if (version != entry["version"] or not re.fullmatch(r"[a-z0-9-]+", service)
                        or not re.fullmatch(r"v[0-9]+(?:(?:beta|alpha)[0-9]+)?", version)):
                    raise InventoryError(f"invalid service/version prefix: {path}")
                catalog.setdefault((service, version), set()).add(code)
                emit(f"control {service} {version} {code} {target}")
    locked = [(row["method"], row["path"], row["operation_id"]) for row in entry["operations"]]
    if not observed or observed != locked:
        raise InventoryError(f"operation projection changed: {entry['route']}")

def generate(directory: Path) -> bytes:
    lock = directory / "inventory.json"
    if lock.is_symlink() or lock.stat().st_size > MAX_SOURCE:
        raise InventoryError("invalid inventory file")
    inventory = load_json(lock.read_bytes())
    records = {record["url"]: record for record in inventory["sources"]}
    if (inventory["format"] != 1 or len(records) != len(inventory["sources"])
            or not len(records) <= MAX_SOURCES):
        raise InventoryError("invalid or duplicate inventory sources")
    sources = Sources(directory)
    fixtures = bytearray()

    def emit(line: str) -> None:
        if len(fixtures) + len(line) + 1 > MAX_FIXTURES or not line.isprintable():
            raise InventoryError("invalid or oversized route fixtures")
        fixtures.extend(line.encode("ascii") + b"\n")

    for line in resource_cases(sources.get(INDEX, records[INDEX])):
        emit(line)
    catalog = {}
    approved, extras = reviewed(inventory)
    for entry in approved["entries"]:
        if entry["disposition"] != "supported":
            continue
        url = entry["schema_url"]
        expected = INDEX.removesuffix("/api") + entry["route"].rstrip("/") + "/" + entry["version"] + "/schema.yml"
        if url != expected or (entry.get("visibility", "public") != "public" and not entry.get("experimental")):
            raise InventoryError("schema URL or visibility mismatch")
        routes(entry, parse_schema(sources.get(url, records[url])), catalog, emit)
    for entry, schema in extras:
        routes(entry | {"route": entry["schema_url"]}, schema, catalog, emit)

    services = sorted({s for s, _ in catalog})
    versions = sorted({v for _, v in catalog})
    codes = sorted(set().union(*catalog.values()))
    if (len(services), len(versions), len(codes), len(catalog)) != (55, 8, 17, 62):
        raise InventoryError("review the changed service, version or locality inventory")
    for service in services:
        for version in versions:
            for code in codes:
                expected = "allow" if code in catalog.get((service, version), set()) else "deny"
                emit(f"{expected} {service} {version} {code}")
    return bytes(fixtures)


def run_contract(fixtures: bytes) -> None:
    # Ask Cargo for the actual dependency artifacts, including split build dirs.
    build = subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--no-default-features",
         "-p", "cloud-sdk", "-p", "cloud-sdk-scaleway", "--message-format=json"],
        cwd=ROOT, stdout=subprocess.PIPE, timeout=300, check=True,
    )
    libraries = {}
    for line in build.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] == "compiler-artifact":
            for name in event["filenames"]:
                if name.endswith(".rlib"):
                    libraries[event["target"]["name"]] = Path(name)
    flags = ["rustc", "--edition", "2024", "-D", "warnings", "scripts/scaleway_routes.rs"]
    for path in sorted({lib.parent for lib in libraries.values()}):
        flags.extend(["-L", "dependency=" + str(path)])
    for library in ["cloud_sdk", "cloud_sdk_scaleway"]:
        flags.extend(["--extern", f"{library}={libraries[library]}"])
    with tempfile.TemporaryDirectory(prefix="scaleway-route-") as directory:
        binary = Path(directory) / "routes"
        subprocess.run(flags + ["-o", str(binary)], cwd=ROOT, timeout=60, check=True)
        subprocess.run([str(binary)], cwd=ROOT, input=fixtures, timeout=60, check=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=DIRECTORY,
                        help="inventory.json and sources/ directory (default: repository lock)")
    args = parser.parse_args()
    try:
        build_parser()
        run_contract(generate(args.directory))
    except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError) as error:
        print(f"Scaleway routes: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
