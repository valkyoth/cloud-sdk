"""Bind every listed pagination shape to its response evidence; do not guess from payloads."""
from __future__ import annotations

import re

from scaleway_field_graph import resolve
from scaleway_source_fetch import InventoryError


SHAPES = {
    ("page", "page_size"): "PageSize",
    ("page", "per_page"): "PerPage",
    ("page_size", "page_token"): "PageToken",
    ("after", "limit"): "After",
}
SELECTORS = {name for pair in SHAPES for name in pair} | {"offset", "next_token", "cursor", "marker"}
MAPS = {"ListServersTypes": "servers", "GetServerTypesAvailability": "servers", "ListVolumesTypes": "volumes"}


def deref(schema: dict, node: dict) -> dict:
    return resolve(schema, node["$ref"]) if "$ref" in node else node


def profile(schema: dict, row: dict, *, ai: bool) -> dict:
    """One deterministic wire profile by method and path, before any response is seen."""
    item = schema["paths"][row["path"]]
    op = item[row["method"].lower()]
    params = [deref(schema, p) for p in item.get("parameters", []) + op.get("parameters", [])]
    query = [p for p in params if p["in"] == "query" and p["name"] in SELECTORS]
    names = tuple(sorted(p["name"] for p in query))
    rate = "Generative" if ai else "RetryAfterOnly"
    if not names:
        return {"rate": rate}
    if names not in SHAPES:
        raise InventoryError("unclassified pagination parameters: " + row["operation_id"])
    style = SHAPES[names]
    size, = (p for p in query if p["name"] in {"per_page", "page_size", "limit"})
    maximum = size["schema"].get("maximum")
    maximum = maximum if maximum is not None and maximum <= 1000 else (
        1000 if re.search(r"\b1000\b", size.get("description", "")) else 100)
    if type(maximum) is not int or maximum <= 0:
        raise InventoryError("pagination size requires an explicit positive ceiling")
    success = [deref(schema, response) for code, response in op["responses"].items() if code.startswith("2")]
    if len(success) != 1:
        raise InventoryError("ambiguous pagination status")
    root = deref(schema, success[0]["content"]["application/json"]["schema"])
    fields = root["properties"]
    kind = "Array"
    collections = [name for name, f in fields.items() if deref(schema, f).get("type") == "array"]
    action = row["operation_id"]
    if not collections and row["path"].startswith("/instance/v1/") and action in MAPS:
        field = MAPS[action]
        if not fields[field].get("additionalProperties") or style != "PerPage":
            raise InventoryError("unexpected paginated map shape")
        kind, collections = "Map", [field]
    if action == "ExportInvoices" and row["path"].startswith("/billing/v2beta1/"):
        if style != "PageSize" or fields.keys() != {"name", "content_type", "content"}:
            raise InventoryError("unexpected billing export shape")
        # No entry count is recoverable from the envelope. Never infer one from bytes.
        return dict(rate=rate, style=style, maximum=maximum, total="Absent", kind="File", field="content")
    if len(collections) != 1:
        raise InventoryError("ambiguous paginated collection: " + action)
    token = "next_page_token" in fields
    after = {"last_id", "has_more"} & fields.keys()
    if token != (style == "PageToken") or after != ({"last_id", "has_more"} if style == "After" else set()):
        raise InventoryError("ambiguous continuation evidence: " + action)
    if "total_count" in fields:
        total = "Body"
    elif style == "PerPage" and row["path"].startswith("/instance/v1/"):
        total = "Header"
    elif style in {"PageToken", "After"}:
        total = "Absent"
    else:
        raise InventoryError("unclassified page total: " + action)
    return dict(rate=rate, style=style, maximum=maximum, total=total, field=collections[0], kind=kind)
