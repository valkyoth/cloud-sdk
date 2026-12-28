"""Walk locked control schemas against reachable request and output models.

This is deliberately not another call to Projection.kind/properties/unwrap:
iterate from the source, including positions absent from the model. Revisit
shared types at each logical use; declarations are also counted separately.
"""
from __future__ import annotations

from collections import Counter

from scaleway_catalog.schema import Model, Type, pascal, snake
from scaleway_compatibility import require
from scaleway_control_wire import body_groups
from scaleway_field_graph import pointer, resolve
from scaleway_projection_rust import tag
from scaleway_supplement_types import ANNOTATION

SCALARS = {
    ("boolean", None): "Boolean", ("string", None): "String",
    ("string", "date-time"): "Timestamp", ("string", "scw-duration"): "Duration",
    ("string", "ip"): "Ip", ("string", "cidr"): "Cidr",
    ("integer", "uint32"): "U32", ("integer", "int32"): "I32",
    ("integer", "uint64"): "U64", ("integer", "int64"): "I64",
    ("number", "double"): "F64", ("number", None): "F64", ("number", "float"): "F32",
}
ANNOTATIONS = {"description", "example", "default", "deprecated"}
STRUCTURE = {
    "object": {"properties", "required", "additionalProperties", "allOf", "oneOf"},
    "array": {"items", "minItems"},
    "string": {"enum", "pattern", "minLength", "maxLength", "contentEncoding"},
    "integer": {"minimum", "maximum"},
    "number": set(), "boolean": set(),
}


def ordinary(node: dict) -> set[str]:
    return {k for k in node if not k.startswith("x-")} - ANNOTATIONS


def shape(schema: dict, raw: dict, where: str) -> tuple[dict, str | None, bool]:
    """Resolve the three admitted nullable forms without losing constraints."""
    nullable = False
    if "type" not in raw and ("oneOf" in raw or "anyOf" in raw):
        mode = "oneOf" if "oneOf" in raw else "anyOf"
        require(ordinary(raw) == {mode} and len(raw[mode]) == 2
                and raw[mode][1] == {"type": "null"}, f"{where}: unknown nullable alternative")
        raw, nullable = raw[mode][0], True
    ref = raw.get("$ref")
    if ref is not None:
        require(ordinary(raw) == {"$ref"}, f"{where}: ignored reference constraint")
        raw = resolve(schema, ref)
    kind = raw["type"]
    if isinstance(kind, list):
        require(not nullable and len(kind) == 2 and kind[1] == "null", f"{where}: unknown union")
        kind, nullable = kind[0], True
    require(kind in STRUCTURE and ordinary(raw) <= STRUCTURE[kind] | {"type", "format"},
            f"{where}: unsupported schema constraint")
    require(kind not in ("array", "object") or "format" not in raw, f"{where}: composite format")
    require("contentEncoding" not in raw or raw["contentEncoding"] == "base64",
            f"{where}: unaccounted encoding")
    return raw | {"type": kind}, ref, nullable


def scalar(node: dict, name: str, hint: str, where: str) -> str:
    spelling = SCALARS.get((node["type"], node.get("format")))
    require(spelling is not None, f"{where}: scalar format")
    if spelling != "String":
        return spelling
    if "contentEncoding" in node or "base64 encoded" in hint.lower():
        return "Base64"
    if name in {"srn", "target_srn", "resource_srn"}:
        return "Srn"
    if name in {"organization_id", "project_id"} or "uuid format" in hint.lower():
        return "Uuid"
    return "String"


def bound(node: dict, keys: tuple[str, ...], where: str) -> int | None:
    values = [node[k] for k in keys if k in node]
    if not values:
        return None
    require(len(values) == 1 and type(values[0]) is int, f"{where}: ambiguous field bounds")
    return values[0]


def names(model: Model, expected: list[tuple[str, str]], where: str) -> None:
    actual = [(f.where, f.name) for f in model.fields]
    if actual != expected:
        missing = [k for k in expected if k not in actual]
        extra = [k for k in actual if k not in expected]
        require(False, f"{where}: {model.name} field order or set: missing {missing[:3]}, extra {extra[:3]}")
    require(len(set(expected)) == len(expected), f"{where}: duplicate wire field")
    assigned = set()
    for field in model.fields:
        symbol = snake(field.name).upper()
        if symbol in assigned:
            symbol = field.where.upper() + "_" + symbol
        require(field.prop == symbol and symbol not in assigned, f"{where}: inaccessible {field.name}")
        assigned.add(symbol)


class Fields:
    """One operation, one address space; count all reachable model occurrences."""

    def __init__(self, key: str, schema: dict, models: dict[str, Model]):
        self.key = key
        self.schema = schema
        self.models = models
        self.visited = set()
        self.active = {}
        self.rows = {}
        self.counts = Counter()
        self.limits = {}

    def add(self, address: str, **facts) -> None:
        require(address not in self.rows and len(self.rows) < 32768 and len(address) <= 4096,
                f"{self.key}: excessive or duplicate field {address[:128]}")
        self.rows[address] = facts

    def member(self, model: Model, address: str, name: str, location: str, reason: str,
               raw: dict, hint: str = "", override: str = "") -> None:
        field, = [f for f in model.fields if (f.name, f.where) == (name, location)]
        where = f"{self.key} {address}"
        require(field.required is bool(reason), f"{where}: wrong presence rule")
        self.kind(model, name, raw, field.kind, address, hint, override)
        nullable = field.kind.optional
        self.counts["members"] += 1
        self.counts["members." + address.split("/")[0] + "." + location] += 1
        self.counts["presence." + (reason or "optional")] += 1
        self.counts["nullable_members"] += int(nullable)
        # Schema-required JSON members need operation-specific evidence.
        # A concrete constructor alone does not exclude other public builders.
        narrowing = None
        if nullable and model.builder:
            if location != "Body":
                narrowing = "non_json_null"
            elif reason and reason != "schema":
                narrowing = "required_null." + reason
        if narrowing:
            self.counts["restriction." + narrowing] += 1
            self.limits[address] = narrowing
        self.rows[address].update(model=model.name, symbol=field.prop, location=location,
                                  presence=reason or "optional", restriction=narrowing)

    def kind(self, model: Model, name: str, raw: dict, t: Type, address: str,
             hint: str = "", override: str = "") -> None:
        where = f"{self.key} {address}"
        require(address.count("/") <= 96 and isinstance(t, Type), f"{where}: deep or missing type")
        node, ref, nullable = shape(self.schema, raw, where)
        require(t.optional is nullable, f"{where}: nullability changed")
        lo = bound(node, ("minLength", "minimum", "minItems"), where)
        hi = bound(node, ("maxLength", "maximum"), where)
        require((t.minimum, t.maximum, t.pattern, t.choices)
                == (lo, hi, node.get("pattern"), tuple(node.get("enum", ()))),
                f"{where}: bounds, pattern or enum changed")
        if node.get("x-time-series-point"):
            require(node["type"] == "array" and not model.builder and not nullable
                    and node.get(ANNOTATION, {}).get("change") == "point"
                    and node["items"] == {"oneOf": [{"type": "string", "format": "date-time"},
                                                     {"type": "number"}]}, f"{where}: point bridge")
            expected = "Point"
        elif node.get("x-open-json"):
            require(node == {"type": "object", "x-open-json": True} and not nullable
                    and address.endswith("/additionalProperties"), f"{where}: open JSON")
            expected = "Structured"
        elif node["type"] == "array":
            expected = "List"
        elif node["type"] == "object":
            expected = "Map" if isinstance(node.get("additionalProperties"), dict) else "Object"
        else:
            text = hint or raw.get("description", node.get("description", ""))
            expected = scalar(node, name, text, where)
        if override:
            require((expected, override) in {("Uuid", "UuidOrDetach"), ("String", "Csv")},
                    f"{where}: wrong local representation")
            expected = override
        require(t.kind == expected, f"{where}: expected {expected}, found {t.kind}")
        self.counts["kind." + expected] += 1
        if "enum" in node:
            self.counts["enum_values"] += len(node["enum"])
        self.add(address, kind=t.kind, nullable=nullable, reference=ref, lower=lo, upper=hi,
                 bridge=node.get(ANNOTATION, {}).get("change"),
                 pattern=t.pattern, choices=t.choices)
        if expected in ("List", "Map"):
            if expected == "Map":
                require(not node.get("properties") and not node.get("required")
                        and not node.get("oneOf") and not node.get("allOf"), f"{where}: mixed map")
            slot = "items" if expected == "List" else "additionalProperties"
            label = name.removesuffix("s") if expected == "List" else name
            self.kind(model, label, node[slot], t.nested, address + "/" + slot)
            self.counts["elements"] += 1
            self.counts["nullable_elements"] += int(t.nested.optional)
        elif expected == "Object":
            require(t.nested in self.models, f"{where}: dangling object")
            nested = self.models[t.nested]
            self.object(nested, node, address, "object" if model.builder else None, ref,
                        model.name + pascal(name))
        else:
            require(t.nested is None, f"{where}: unexpected nested representation")
        self.rows[address]["rust_type"] = tag(t)

    def object(self, model: Model, node: dict, address: str, builder: str | None,
               ref: str | None, fallback: str, *, parameters=(), query=None,
               policy=frozenset(), sdk=frozenset()) -> None:
        where = f"{self.key} {address}"
        self.visited.add(model.name)
        require(self.models.get(model.name) is model and model.builder == builder,
                f"{where}: wrong request/response model or missing constructor")
        require(node["type"] == "object" and node.get("additionalProperties", False) is False,
                f"{where}: unaccounted object or map")
        if builder != "request":
            require(model.help == (ref or fallback).split("/")[-1], f"{where}: wrong reference target")
        # Back edges (notably Dedibox Offer -> ServerOffer -> Offer) must target
        # the same declaration. Siblings still get their own full traversal.
        if ref and ref in self.active:
            target, parent = self.active[ref]
            require(model.name == target, f"{where}: changed recursive target")
            self.rows[address]["back_edge"] = parent
            self.counts["back_edges"] += 1
            return
        if ref:
            self.active[ref] = (model.name, address)
        props = node.get("properties", {})
        declared = set(node.get("required", []))
        require((declared | sdk | policy) <= props.keys(), f"{where}: unknown required property")
        names(model, [*parameters, *(("Body", k) for k in props)], where)
        require(model.money is (props.keys() == {"currency_code", "units", "nanos"}),
                f"{where}: monetary representation changed")
        groups = body_groups(node)
        query = query or {"mandatory": [], "exclusive": []}
        for mode, actual in (("mandatory", model.mandatory), ("exclusive", model.groups)):
            expected = groups[mode] + query[mode]
            require(actual == expected, f"{where}: {mode} choices changed")
            self.counts["choices." + mode] += len(actual)
            for group in actual:
                selected = [field for field in model.fields if field.name in group]
                require(len(selected) == len(group) and len({f.where for f in selected}) == 1,
                        f"{where}: ambiguous {mode} group {group}")
                require(len(group) == 1 or not any(field.required for field in selected),
                        f"{where}: constructor masks {mode} arms {group}")
        for name, raw in props.items():
            reason = ""
            if name in declared:
                reason = "schema"
            elif builder and raw.get("x-python-required"):
                reason = "sdk_nested"
            elif name in sdk:
                reason = "sdk_review"
            elif name in policy:
                reason = "product"
            override = ""
            if (self.key, builder, name) == ("vpc_gw/v2/Api/UpdateIP", "request", "gateway_id"):
                require("Empty string to detach" in raw.get("description", ""), f"{where}: detach")
                override = "UuidOrDetach"
            self.member(model, address + "/properties/" + pointer(name), name, "Body", reason,
                        raw, override=override)
        if ref:
            del self.active[ref]
