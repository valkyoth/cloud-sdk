"""Static type evidence from the existing pinned Scaleway Go SDK archives."""

from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
import re

from scaleway_clients import AUDIT_TYPES, PINS, read_source
from scaleway_compatibility import require
from scaleway_inventory import load_json
import scaleway_sdk_surface as go
from scaleway_sdk_wire import structure


@dataclass(frozen=True)
class Evidence:
    """A field in a pinned package, or an explicitly identified sibling/bridge."""

    kind: str
    field: str
    file: str
    basis: str = "go"

    def annotation(self) -> dict:
        # These common bridges are referenced by Go packages, not declared in them.
        if self.basis in {"file-bridge", "metadata-bridge"}:
            file, kind = ("scwfile", "str") if self.basis == "file-bridge" else ("timeseries", "Dict[str, str]")
            return {"source": "https://github.com/scaleway/scaleway-sdk-python/blob/"
                    + PINS["python"][0] + f"/scaleway-core/scaleway_core/bridge/{file}.py",
                    "declaration": self.field, "python-type": kind, "basis": self.basis,
                    "go-package": go.RAW + self.file}
        return {"source": go.RAW + self.file, "declaration": self.field,
                "go-type": self.kind, "basis": self.basis}


class Package:
    """Read only declarations and route literals, without running any SDK code."""

    def __init__(self, path: str, text: str):
        self.path = path
        self.structs = {}
        self.requests = {}
        self.cache = {}
        for match in re.finditer(r"^type (\w+) struct(?:\{\}$| \{\n(.*?)^}$)", text, re.M | re.S):
            key = match[1].lower()
            require(key not in self.structs, f"ambiguous SDK model {key}")
            self.structs[key] = (match[1], match[2] or "")
        for route, body in go.requests(text):
            wire = go.key(route)
            require(wire not in self.requests, "duplicate Go wire")
            match = re.search(r"\((?:req|request) \*(\w+)", body.splitlines()[0])
            self.requests[wire] = (match[1] if match else None, "scwReq.SetBody(req)" in body)
        self.has_file = "scw.File" in text
        self.has_timeseries = "scw.TimeSeries" in text

    def request(self, row: dict) -> str:
        name, body = self.requests.get(go.key(row), (None, False))
        require(name and body, f"unproven JSON body: {row['operation_id']}")
        return name

    def fields(self, model: str) -> dict[str, Evidence]:
        """Match OpenAPI nested names to flattened Go struct names, including acronyms."""
        key = re.sub(r"^scaleway\.[^.]+\.v[a-z0-9]+\.", "", model)
        key = key.removeprefix("Input.").replace(".", "").lower()
        require(key in self.structs, f"unknown SDK model: {model}")
        if key not in self.cache:
            name, body = self.structs[key]
            parsed = structure(re.sub(r"^\t//$", "", body, flags=re.M))
            fields = {}
            for field in parsed.fields.values():
                if field.tag != "-":
                    require(field.tag not in fields, f"repeated wire field: {name}")
                    fields[field.tag] = Evidence(field.kind, f"{name}.{field.name}", self.path)
            self.cache[key] = fields
        return self.cache[key]

    def field(self, model: str, name: str) -> Evidence:
        fields = self.fields(model)
        require(name in fields, f"missing SDK field: {model}.{name}")
        return fields[name]


@lru_cache(maxsize=1)
def _packages() -> dict[tuple[str, str], Package]:
    control = load_json(go.read(go.DIRECTORY / "inventory.json"))
    files, _ = go.sources(control, go.DIRECTORY, go.SDK)
    routes = {}
    for path, text in files.items():
        package = Package(path, text)
        for wire in package.requests:
            require(wire not in routes, "ambiguous SDK package")
            routes[wire] = package
    return routes


class Types:
    """Resolve missing types against the package bound by the exact HTTP operations."""

    def __init__(self, entry: dict, schema: dict):
        self.rows = {row["operation_id"]: row for row in entry["operations"]}
        packages = _packages()
        matches = {packages[go.key(row)] for row in self.rows.values() if go.key(row) in packages}
        require(len(matches) == 1, "supplement requires exactly one SDK package")
        self.package = next(iter(matches))
        self.family = entry["family"]
        self.shapes = schema["components"]["schemas"]

    def empty(self, parent: str, request: bool) -> None:
        # This response marker predates its inclusion in the pinned Go client.
        if not request and self.family == "audit_trail" and parent == "scaleway.audit_trail.v1alpha1.AccountFolderInfo":
            types = read_source(AUDIT_TYPES)
            require(self.shapes[parent] == {"type": "object"}
                    and types.count("export interface AccountFolderInfo ") == 1
                    and "\nexport interface AccountFolderInfo {\n}\n" in types
                    and "\n  accountFolderInfo?: AccountFolderInfo | null\n" in types,
                    "unreviewed Audit Trail account folder marker")
            return
        model = self.package.request(self.rows[parent]) if request else parent
        require(not self.package.fields(model), f"nonempty SDK model: {parent}")

    def field(self, parent: str, name: str, request: bool) -> Evidence:
        """A missing SDK route is not permission to guess the shape from a field name."""
        package = self.package
        if request and self.family == "instance" and parent == "SetVolume" and name == "tags":
            volume = "scaleway.instance.v1.Volume"
            tags = self.shapes[volume]["properties"]["tags"]
            field = package.field(volume, "tags")
            require(tags["items"] == {"type": "string"} and field.kind == "[]string",
                    "instance volume tags changed")
            return Evidence(field.kind, field.field, package.path, "volume-sibling")
        if request:
            return package.field(package.request(self.rows[parent]), name)
        if parent == "scaleway.std.File" and name == "content":
            require(package.has_file, "missing SDK File bridge")
            return Evidence("[]byte", "ScwFile.content", package.path, "file-bridge")
        if parent == "scaleway.std.TimeSeries" and name == "metadata":
            require(package.has_timeseries, "missing SDK TimeSeries bridge")
            return Evidence("map[string]string", "TimeSeries.metadata", package.path, "metadata-bridge")
        if parent == "scaleway.std.MapStringStringValue" and not name:
            return package.field("UpdateRouteRequestRestConfig", "headers")
        if parent == "scaleway.std.StringsValue" and not name:
            if self.family == "functions":
                return package.field("DownloadURL", "headers")
            names = ("SetImage", "SetPlacementGroup", "SetSnapshot")
            fields = [package.field(package.request(self.rows[k]), "tags") for k in names]
            require(all(f.kind == "*[]string" for f in fields), "shared tags disagree")
            return Evidence("*[]string", ", ".join(f.field for f in fields), package.path, "shared-tags")
        return package.field(parent, name)


    def wrapper(self, model: str, kind: str, schema: dict) -> Evidence:
        """Check each use of a scalar incorrectly documented as a {value: ...} object."""
        ref = "#/components/schemas/" + model
        names = set()
        for parent, obj in self.shapes.items():
            for key, prop in obj.get("properties", {}).items():
                if prop.get("$ref") == ref:
                    names.add(self.field(parent, key, False))
        for item in schema["paths"].values():
            for op in item.values():
                if isinstance(op, dict) and "requestBody" in op:
                    body = op["requestBody"]["content"]["application/json"]["schema"]
                    for key, prop in body.get("properties", {}).items():
                        if prop.get("$ref") == ref:
                            names.add(self.field(op["operationId"], key, True))
        require(names and all(f.kind == kind for f in names), "inconsistent protobuf scalar uses")
        return Evidence(kind, ", ".join(sorted(f.field for f in names)), self.package.path, "scalar-bridge")
