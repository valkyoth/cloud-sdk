"""Join the original source graph to the independently audited field uses.

Unlike a model walk, the contract graph expands each shared reference only
once per operation. All its wire positions must have a concrete disposition.
"""
from __future__ import annotations

from scaleway_compatibility import require
from scaleway_field_graph import operation_graph, pointer
from scaleway_projection_fields import Fields
from scaleway_projection_operations import RAW_GET, RAW_SET


def category(address: str) -> str | None:
    parts = address.split("/")
    if len(parts) == 3 and parts[0] == "request" and parts[1] in ("path", "query", "header", "cookie"):
        return "parameters"
    if len(parts) > 1 and parts[-2] == "properties":
        return "properties"
    if parts[-1] in {"items", "additionalProperties"}:
        return "elements"
    return None


def target(graph: dict, address: str) -> str:
    """Follow a nullable wrapper and a local reference, preserving its original spelling."""
    attrs = graph[address]
    if "type" not in attrs:
        for union in ("oneOf", "anyOf"):
            arm = address + "/" + union
            if graph.get(arm + "/1") == {"type": "null"}:
                address = arm + "/0"
                break
    return graph[address].get("$ref", address)


def bind(fields: Fields, source: dict, record: dict) -> None:
    graph = operation_graph(source, record["path"], record["method"])
    expected = {}
    placeholders = {}
    for address in graph:
        if kind := category(address):
            expected[address] = kind
            if kind == "properties" and address.split("/")[-1].startswith("<"):
                parent = address.rsplit("/", 2)[0]
                require(parent not in placeholders, f"{fields.key}: ambiguous map placeholder")
                placeholders[parent] = address
    status = "response/" + record["response"]["status"]
    roots = {}
    for logical, path, key in (("request/body", "request/body", "request"),
                               (status + "/body", status, "response")):
        if media := record[key]["media"]:
            roots[logical] = target(graph, path + "/content/" + pointer(media) + "/schema")

    seen = set()
    for name, fact in fields.rows.items():
        where = f"{fields.key} {name}"
        if name == "request/raw" and fields.key == RAW_SET:
            fact["source_address"] = roots["request/body"]
            continue
        if name == status + "/raw" and fields.key == RAW_GET:
            file = roots[status + "/body"]
            keys = [file + "/properties/" + k for k in fact["replaces"]]
            seen.update(keys)
            fact["source_address"] = keys
            fields.counts["bridge.raw_file_members"] += len(keys)
            continue
        if category(name) == "parameters":
            seen.add(name)
            position = name + "/schema"
        elif category(name) == "properties":
            parent, _, key = name.rsplit("/", 2)
            position = roots[parent] + "/properties/" + key
            seen.add(position)
        else:
            parent, slot = name.rsplit("/", 1)
            require(slot in {"items", "additionalProperties"}, f"{where}: unknown address")
            base = roots[parent]
            position = base + "/" + slot
            if slot == "additionalProperties" and base in placeholders:
                require(fields.rows[parent]["bridge"] in {"map", "open-map"},
                        f"{where}: unreviewed dictionary substitution")
                position = placeholders[base]
                fields.counts["bridge.map_placeholders"] += 1
            if position not in graph:
                # The SDK supplies a missing string element on an array,
                # including arrays held as values inside a typed map.
                expected_kind = "Uuid" if parent.endswith("/properties/project_ids") else "String"
                require(slot == "items" and graph[base].get("type") == ["array", "null"]
                        and fact["kind"] == expected_kind and not fact["nullable"]
                        and (fields.rows[parent]["bridge"] == "items" or base in placeholders.values()),
                        f"{where}: element lacks a source declaration or typed supplement")
                fact.update(source_address=base, supplied_item=True)
                fields.counts["bridge.supplied_items"] += 1
                continue
            seen.add(position)
        require(position in graph, f"{where}: no graph address: {position}")
        fact["source_address"] = position
        roots[name] = node = target(graph, position)
        if fact.get("reference"):
            require(node == fact["reference"], f"{where}: changed source reference")
        if fact.get("bridge") == "scalar":
            # The protobuf value wrapper is transported as a nullable scalar.
            member = node + "/properties/value"
            original = graph[member]
            require(fact["nullable"] and
                    ((fact["kind"] == "Base64" and original == {"type": "string"}) or
                     (fact["kind"] == "F32" and original == {"type": "number", "format": "float"}) or
                     (fact["kind"] == "F64" and original == {"type": "number", "format": "double"})),
                    f"{where}: scalar wrapper mismatch")
            seen.add(member)
            fact["wrapper_member"] = member
            fields.counts["bridge.scalar_members"] += 1
        if fact["kind"] == "Point":
            # The point adapter consumes the heterogeneous pair together.
            seen.add(node + "/items")
            fields.counts["bridge.point_items"] += 1
    require(seen == expected.keys(), f"{fields.key}: source positions missing "
            f"{sorted(expected.keys() - seen)[:3]}, extra {sorted(seen - expected.keys())[:3]}")
    for kind in expected.values():
        fields.counts["graph." + kind] += 1
    fields.counts["graph.positions"] += len(expected)
