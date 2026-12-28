"""Bounded neutral drift projections and payload-free Scaleway review details."""

from __future__ import annotations

from dataclasses import dataclass, field
from decimal import Decimal
import hashlib
from html.parser import HTMLParser
import re

from provider_drift_model import (
    CATEGORIES, CHANGE_KINDS, LOCK_FORMAT, MAX_DOCUMENT_BYTES, MAX_ROWS_PER_CATEGORY,
    OBSERVATION_FORMAT, canonical_bytes, canonical_sha256, read_bounded_json,
    validate_lock, validate_observation, validate_plugin,
)
from provider_drift_report import build_report
from scaleway_discovery import INDEX
from scaleway_inventory import ROOT, operations, parse_schema
from scaleway_source_fetch import InventoryError, MAX_SOURCE

PLUGIN = ROOT / "provider-drift/plugins/normalized-json-v1.json"
MAX_DETAILS = 8192
MAX_POINTER = 1024
MAX_LINE = 2048


def fingerprint(node: object) -> str:
    """Hash a typed tree; do not coerce Decimal to float or a user string."""
    def typed(value):
        if isinstance(value, Decimal):
            return ["decimal", str(value)]
        if isinstance(value, dict):
            return ["object", [[key, typed(value[key])] for key in sorted(value)]]
        if isinstance(value, list):
            return ["array", [typed(item) for item in value]]
        return value

    return canonical_sha256(typed(node))


class IndexPolicy(HTMLParser):
    """Fingerprint visible words and links independently of script and build churn."""

    def __init__(self, build: str) -> None:
        super().__init__()
        self.build = build
        self.hidden = False
        self.digest = hashlib.sha256()

    def handle_starttag(self, tag, attrs):
        self.hidden = tag in {"style", "script"}
        if tag == "a":
            self.digest.update(canonical_bytes(["href", dict(attrs).get("href")]))

    def handle_endtag(self, tag):
        if tag in {"style", "script"}:
            self.hidden = False

    def handle_data(self, data):
        if not self.hidden:
            for word in data.split():
                if word != self.build:
                    self.digest.update(canonical_bytes(["word", word]))


@dataclass
class Profile:
    """One compact review model; only stable identifiers reach diagnostics."""

    index_sha256: str
    contracts: dict = field(default_factory=lambda: {key: [] for key in CATEGORIES})
    labels: dict = field(default_factory=dict)
    schemas: dict = field(default_factory=dict)

    def add(self, category: str, identity: str, values: dict, label: str | None = None):
        rows = self.contracts[category]
        if len(rows) >= MAX_ROWS_PER_CATEGORY:
            raise InventoryError("neutral row limit exceeded")
        if label:
            if len(label) > MAX_LINE or not label.isascii() or not label.isprintable():
                raise InventoryError("invalid review identity")
            self.labels[category, identity] = label
        rows.append({"id": identity, "values": values})

    def evidence(self, identity: str, record: dict):
        self.add("schemas", "source/" + identity, {
            "url": canonical_sha256(record["url"]), "sha256": record["sha256"],
            "bytes": record["size_bytes"],
        })

    def document(self, *, lock: bool = False) -> dict:
        plugin = validate_plugin(read_bounded_json(PLUGIN, "drift plugin"))
        if (plugin["id"], plugin["version"]) != ("normalized-json", 1):
            raise InventoryError("unreviewed drift plugin")
        common = {"provider": "scaleway", "plugin": {"id": plugin["id"], "version": 1},
                  "sources": [{"id": "index", "url": INDEX, "sha256": self.index_sha256,
                               "max_bytes": MAX_SOURCE}], "contracts": self.contracts}
        if lock:
            policy = {kind: "blocking" for kind in CHANGE_KINDS}
            protected = {"authentication", "endpoints", "schemas"}
            common.update(format=LOCK_FORMAT, owners={
                "provider": "scaleway", "security": "security", "release": "release",
            }, compatibility={key: {**policy, "owner": "security" if key in protected else "provider"}
                              for key in CATEGORIES})
            result = validate_lock(common)
        else:
            result = validate_observation(dict(common, format=OBSERVATION_FORMAT))
        if len(canonical_bytes(result)) > MAX_DOCUMENT_BYTES:
            raise InventoryError("neutral evidence exceeds document bound")
        return result

    def catalog(self, entries: list[dict], build: str, index: bytes, bundle: dict):
        policy = IndexPolicy(build)
        policy.feed(index.decode("utf-8"))
        policy.close()
        self.add("schemas", "index-policy", {"words-and-links": policy.digest.hexdigest()})
        self.add("schemas", "documentation-build", {"version": build})
        self.evidence("catalog-bundle", bundle)
        for family in sorted({entry["family"] for entry in entries}):
            self.add("schemas", "family/" + family, {})
        for entry in entries:
            identity = schema_id(entry)
            self.add("schemas", "catalog" + identity, {
                key.lower(): canonical_sha256(value) for key, value in entry.items()
            })

    def schema(self, entry: dict, raw: bytes, record: dict):
        """Keep all OpenAPI nodes (including extensions and unused components)."""
        identity = schema_id(entry)
        parsed = parse_schema(raw)
        rows = operations(entry, parsed, allow_unassigned=True)
        if not isinstance(parsed["info"].get("title"), str) or not parsed["info"]["title"]:
            raise InventoryError("missing schema title")
        components = parsed.get("components", {})
        if not isinstance(components, dict):
            raise InventoryError("invalid components")
        self.evidence("schema" + identity, record)
        self.schemas["shape" + identity] = raw
        self.add("schemas", "shape" + identity, {"contract": fingerprint(parsed)})
        self.add("authentication", "auth" + identity, {
            "requirements": fingerprint(parsed.get("security")),
            "schemes": fingerprint(components.get("securitySchemes")),
        })
        self.add("endpoints", "servers" + identity, {"servers": fingerprint(parsed.get("servers"))})
        for row in rows:
            method, path = row["method"], row["path"]
            key = "op/" + canonical_sha256([identity, method, path])
            operation = parsed["paths"][path][method.lower()]
            name = row["operation_id"]
            if not re.fullmatch(r"[a-zA-Z0-9._-]{1,128}", name):
                name = "id-sha256:" + canonical_sha256(name)
            self.add("operations", key, {
                "operation-id": canonical_sha256(row["operation_id"]),
                "deprecated": row["deprecated"], "shape": fingerprint(operation),
            }, f"{identity} {method} {path} ({name})")


def schema_id(entry: dict) -> str:
    return entry["route"].rstrip("/") + "/" + entry["version"]


def _segment(key: str) -> str:
    if not re.fullmatch(r"[A-Za-z0-9_/.~{}$+:*%,-]{1,256}", key):
        return "key-sha256:" + canonical_sha256(key)
    return key.replace("~", "~0").replace("/", "~1")


def differences(old, new, prefix="", *, prose=False):
    """Yield typed, exact RFC 6901 locations, never the source values."""
    if len(prefix) > MAX_POINTER:
        raise InventoryError("review pointer exceeds bound")
    if type(old) is type(new) and isinstance(old, dict):
        for key in sorted(old.keys() | new.keys()):
            pointer = prefix + "/" + _segment(key)
            text = prose or (key in {"description", "summary"} and
                             isinstance(old.get(key, ""), str) and isinstance(new.get(key, ""), str))
            if key not in old or key not in new:
                yield "added" if key in new else "removed", pointer, text
            else:
                yield from differences(old[key], new[key], pointer, prose=text)
    elif type(old) is type(new) and isinstance(old, list):
        for i in range(max(len(old), len(new))):
            pointer = f"{prefix}/{i}"
            if i >= min(len(old), len(new)):
                yield "added" if i >= len(old) else "removed", pointer, prose
            else:
                yield from differences(old[i], new[i], pointer, prose=prose)
    elif type(old) is not type(new) or old != new or (
            isinstance(old, Decimal) and old.as_tuple() != new.as_tuple()):
        yield "changed", prefix, prose


class Review:
    """Fail closed instead of silently truncating a candidate diff."""

    def __init__(self):
        self.lines = []
        self.size = 0

    def append(self, line: str):
        self.size += len(line) + 1
        if (len(self.lines) >= MAX_DETAILS or self.size > MAX_DOCUMENT_BYTES or
                len(line) > MAX_LINE or not line.isascii() or not line.isprintable()):
            raise InventoryError("review exceeds output bounds")
        self.lines.append(line)

    def compare(self, old: Profile, new: Profile) -> dict:
        report = build_report(old.document(lock=True), new.document())
        if len(canonical_bytes(report)) > MAX_DOCUMENT_BYTES:
            raise InventoryError("neutral drift report exceeds bound")
        changed = {item["id"] for item in report["changes"]}

        def display(item):
            key = item["category"], item["id"]
            return new.labels.get(key, old.labels.get(key, item["id"]))

        for change in sorted(report["changes"], key=lambda item: (item["category"], display(item))):
            key, category = change["id"], change["category"]
            label = display(change)
            detail = ", ".join(path for path in change["fields"] if path)
            if category == "operations" and "/operation-id" in change["fields"]:
                label = old.labels[category, key] + " -> " + label
            if key.startswith("source/schema/") and key.replace("source/schema/", "shape/", 1) not in changed:
                detail = "bytes only; parsed schema unchanged"
            self.append(f"{change['kind']} {category} {label}" + (f": {detail}" if detail else ""))
            if change["kind"] == "changed" and key in old.schemas:
                left = parse_schema(old.schemas[key])
                right = parse_schema(new.schemas[key])
                for kind, pointer, prose in differences(left, right):
                    self.append(f"  {kind} {'prose' if prose else 'contract'} {pointer}")
        return report
