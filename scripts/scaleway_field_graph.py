"""Stable, bounded declaration addresses, including references and nested variants."""

from __future__ import annotations

from decimal import Decimal
import hashlib
import json
import re

from scaleway_compatibility import require
from scaleway_inventory import METHODS
from scaleway_path import validate_operation_path
from scaleway_source_fetch import InventoryError


def canonical(value: object) -> bytes:
    # Decimal is the original exact JSON number, not a quoted string or a float.
    if isinstance(value, Decimal):
        if not value.is_finite():
            raise InventoryError("unrepresentable schema number")
        return str(value).encode("ascii")
    if isinstance(value, dict):
        return b"{" + b",".join(canonical(k) + b":" + canonical(value[k]) for k in sorted(value)) + b"}"
    if isinstance(value, list):
        return b"[" + b",".join(canonical(x) for x in value) + b"]"
    return json.dumps(value, ensure_ascii=True, allow_nan=False).encode("ascii")


def fingerprint(value: object) -> str:
    return hashlib.sha256(canonical(value)).hexdigest()


def pointer(name: str) -> str:
    return name.replace("~", "~0").replace("/", "~1")


def resolve(schema: dict, ref: str) -> dict:
    require(isinstance(ref, str) and ref.startswith("#/") and len(ref) <= 1024, "invalid reference")
    target = schema
    for part in ref[2:].split("/"):
        key = part.replace("~1", "/").replace("~0", "~")
        require(isinstance(target, dict) and key in target, "unresolved field reference")
        target = target[key]
    require(isinstance(target, dict), "reference is not an object")
    return target


class Fields:
    """One graph per operation. Shared/recursive shapes expand once per graph."""

    def __init__(self, schema: dict):
        self.schema = schema
        self.rows = {}
        self.pending = {}
        self.visited = set()

    def add(self, key: str, attributes: dict) -> None:
        require(key not in self.rows and 0 < len(key) <= 4096 and len(self.rows) < 32768,
                f"duplicate or excessive field address: {key[:200]}")
        self.rows[key] = attributes

    def shape(self, key: str, node: dict, depth: int = 0) -> None:
        require(depth <= 64 and isinstance(node, dict), "non-object or deep schema")
        children = {"properties", "items", "oneOf", "anyOf", "allOf", "not",
                    "additionalProperties", "prefixItems"}
        attributes = {k: v for k, v in node.items() if k not in children}
        self.add(key, attributes)
        if "$ref" in node:
            ref = node["$ref"]
            if ref not in self.visited:
                self.pending[ref] = resolve(self.schema, ref)
        for name, value in node.get("properties", {}).items():
            self.shape(f"{key}/properties/{pointer(name)}", value, depth + 1)
        for choice in ("oneOf", "anyOf", "allOf", "prefixItems"):
            if choice in node:
                require(isinstance(node[choice], list) and node[choice], "missing composition")
                for i, branch in enumerate(node[choice]):
                    self.shape(f"{key}/{choice}/{i}", branch, depth + 1)
        for name in ("items", "not", "additionalProperties"):
            if name in node:
                if isinstance(node[name], bool):
                    attributes[name] = node[name]
                else:
                    self.shape(f"{key}/{name}", node[name], depth + 1)

    def complete(self) -> dict:
        while self.pending:
            ref, node = self.pending.popitem()
            self.visited.add(ref)
            self.shape(ref, node)
        return self.rows

    def content(self, key: str, envelope: dict) -> None:
        self.add(key, {k: v for k, v in envelope.items() if k not in {"headers", "content"}})
        for name, header in envelope.get("headers", {}).items():
            address = key + "/headers/" + pointer(name.lower())
            self.add(address, {k: v for k, v in header.items() if k != "schema"})
            if "schema" in header:
                self.shape(address + "/schema", header["schema"])
        for media, part in envelope.get("content", {}).items():
            address = key + "/content/" + pointer(media)
            self.add(address, {k: v for k, v in part.items() if k != "schema"})
            if "schema" in part:
                self.shape(address + "/schema", part["schema"])


def operation_graph(schema: dict, path: str, method: str) -> dict:
    validate_operation_path(path)
    require(method.lower() in METHODS, "unknown method")
    item = schema["paths"][path]
    op = item[method.lower()]
    graph = Fields(schema)
    graph.add("operation", dict(method=method, path=path, servers=op.get("servers",
                              item.get("servers", schema["servers"])),
                              auth=op.get("security", schema.get("security", [])),
                              schemes=schema.get("components", {}).get("securitySchemes", {}),
                              openapi=schema["openapi"],
                              attributes={k: v for k, v in op.items() if k not in
                                          {"parameters", "responses", "requestBody", "x-codeSamples"}}))
    path_names = set()
    for part in [*item.get("parameters", []), *op.get("parameters", [])]:
        if "$ref" in part:
            part = resolve(schema, part["$ref"])
        place, name = part["in"], part["name"]
        require(place in {"path", "query", "header", "cookie"} and name, "invalid parameter")
        if place == "path":
            path_names.add(name)
        key = "request/" + place + "/" + pointer(name.lower() if place == "header" else name)
        graph.add(key, {k: v for k, v in part.items() if k != "schema"})
        graph.shape(key + "/schema", part["schema"])
    require(set(re.findall(r"\{([^}]+)\}", path)) == path_names, "unbound path parameter")
    if "requestBody" in op:
        body = op["requestBody"]
        graph.content("request/body", resolve(schema, body["$ref"]) if "$ref" in body else body)
    require(op["responses"], "missing status evidence")
    for status, response in op["responses"].items():
        if "$ref" in response:
            response = resolve(schema, response["$ref"])
        graph.content("response/" + status, response)
    return graph.complete()


def aws_graph(model: dict, action: str) -> dict:
    """Record upstream shapes, without promoting their optional members to supported."""
    if action not in model["operations"]:
        require(action in {"POST object", "OPTIONS object"}, "unknown AWS operation")
        return {"documented-form": {"name": action}}
    operation = model["operations"][action]
    result = {"standard": operation}
    pending = [row["shape"] for row in [operation.get("input", {}), operation.get("output", {}),
                                       *operation.get("errors", [])] if "shape" in row]
    while pending:
        name = pending.pop()
        address = "standard/shapes/" + pointer(name)
        if address in result:
            continue
        require(len(result) < 32768, "AWS model graph limit")
        shape = model["shapes"][name]
        result[address] = {k: v for k, v in shape.items() if k != "members"}
        for label, member in shape.get("members", {}).items():
            result[address + "/" + pointer(label)] = member
            pending.append(member["shape"])
        pending.extend(shape[k]["shape"] for k in ("key", "value", "member") if k in shape)
    return result
