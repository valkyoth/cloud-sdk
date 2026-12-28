"""Lower only the supported subset of control schemas. Never use a generic JSON fallback."""
from __future__ import annotations

from dataclasses import dataclass, field
import re

from scaleway_compatibility import require
from scaleway_field_graph import fingerprint
from scaleway_pagination import deref
from scaleway_source_fetch import InventoryError


def snake(value: str) -> str:
    name = re.sub(r"[^_A-Za-z0-9]+", "_", value)
    name = re.sub("([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    name = re.sub("([a-z0-9])([A-Z])", r"\1_\2", name).strip("_").lower()
    require(bool(name), "empty field identifier")
    if name[0].isdigit():
        name = "n_" + name
    if name in {"self", "super", "crate", "type", "ref", "mod", "move", "async", "loop", "enum",
                "box", "as", "use", "impl", "static", "let", "const", "match", "in", "gen", "for",
                "fn", "where", "unsafe", "pub", "extern", "dyn", "trait", "default", "struct",
                "yield", "true", "false", "return", "final", "try", "do", "if", "else", "abstract",
                "continue", "break", "mut", "while", "become", "unsized", "override", "await"}:
        name += "_"
    return name


def pascal(value: str) -> str:
    result = "".join(w.title() for w in snake(value).split("_"))
    return result if result != "Self" else "SelfValue"


def referenced_name(ref: str, fallback: str) -> str:
    if not ref:
        return fallback
    sections = re.split(r"\.v\d+(?:(?:alpha|beta)\d+)?\.", ref.split("/")[-1])
    raw = sections[-1].removeprefix("scaleway.std.")
    return "".join(part if re.fullmatch(r"[A-Z][A-Za-z0-9]*", part) else pascal(part)
                   for part in raw.split("."))


@dataclass
class Type:
    kind: str
    optional: bool = False  # explicit null, independent of presence
    nested: str | Type | None = None
    pattern: str | None = None
    minimum: int | None = None
    maximum: int | None = None
    choices: tuple[str, ...] = ()


@dataclass
class Property:
    name: str
    where: str
    kind: Type
    required: bool
    help: str
    prop: str = ""

    def __post_init__(self):
        require(bool(re.fullmatch(r"[-a-zA-Z0-9._<>]+", self.name)), "unknown property spelling " + self.name)
        self.prop = snake(self.name).upper()


@dataclass
class Model:
    name: str
    help: str
    fields: list[Property] = field(default_factory=list)
    mandatory: list[list[str]] = field(default_factory=list)
    groups: list[list[str]] = field(default_factory=list)
    money: bool = False
    builder: str | None = None

    def append(self, prop: Property) -> None:
        require(not any(f.where == prop.where and f.name == prop.name for f in self.fields),
                f"{self.name}: duplicate {prop.name}")
        if prop.prop in {f.prop for f in self.fields}:
            prop.prop = prop.where.upper() + "_" + prop.prop
        require(prop.prop not in {f.prop for f in self.fields}, "ambiguous field identifier")
        self.fields.append(prop)


FORMAT = {
    ("boolean", None): "Boolean", ("string", None): "String",
    ("string", "date-time"): "Timestamp", ("string", "scw-duration"): "Duration",
    ("string", "ip"): "Ip", ("string", "cidr"): "Cidr",
    ("integer", "uint32"): "U32", ("integer", "int32"): "I32",
    ("integer", "uint64"): "U64", ("integer", "int64"): "I64",
    ("number", "double"): "F64", ("number", None): "F64", ("number", "float"): "F32",
}
SUPPORTED = {"type", "description", "format", "properties", "items", "enum", "example", "default",
             "required", "pattern", "minimum", "maximum", "minLength", "maxLength", "minItems",
             "oneOf", "allOf", "deprecated", "contentEncoding", "additionalProperties"}


def unwrap(schema: dict, raw: dict) -> tuple[dict, str | None, bool]:
    """Normalize nullable references but preserve original field annotations."""
    op = raw
    null = False
    annotations = {"description", "deprecated", "example", "default"}
    def ordinary(value):
        return {key for key in value if not key.startswith("x-")} - annotations
    if "anyOf" in raw or "oneOf" in raw and not raw.get("type"):
        require(ordinary(raw) in ({"oneOf"}, {"anyOf"}), "nullable constraints need review")
        choice = raw.get("anyOf", raw.get("oneOf"))
        require(len(choice) == 2 and choice[1] == {"type": "null"}, "unknown nullable variant")
        op = choice[0]
        null = True
    if "$ref" in op:
        require(ordinary(op) == {"$ref"}, "reference constraints need review")
    node = deref(schema, op)
    unknown = [k for k in node if not k.startswith("x-") and k not in SUPPORTED]
    require(not unknown, f"unimplemented field constraints {unknown}")
    name = node["type"]
    if isinstance(name, list):
        require(not null and len(name) == 2 and name[1] == "null", "unknown type union")
        name, null = name[0], True
    if "contentEncoding" in node:
        require(name == "string" and node["contentEncoding"] == "base64", "unknown encoding")
    require(not ({"allOf","oneOf","properties","required","additionalProperties"} & node.keys())
            or name == "object", "object constraint on a scalar")
    require(not ({"minItems","items"} & node.keys()) or name == "array", "unexpected array constraint")
    require(not ({"pattern","enum","minLength","maxLength"} & node.keys()) or name == "string",
            "unexpected string constraint")
    require(not ({"minimum","maximum"} & node.keys()) or name == "integer", "unsupported range")
    return node | {"type": name}, op.get("$ref"), null


def size(node: dict, *keys: str) -> int | None:
    values = [node[k] for k in keys if k in node]
    if not values:
        return None
    require(len(values) == 1 and type(values[0]) is int and -(2**63) <= values[0] < 2**64,
            "non-integral or ambiguous size constraint")
    return values[0]


def base_type(node: dict, name: str, help_text: str) -> str:
    result = FORMAT.get((node["type"], node.get("format")))
    require(result is not None, f"unknown scalar {name} {node.get('format')}")
    if result == "String":
        if node.get("contentEncoding") == "base64" or "base64 encoded" in help_text.lower():
            return "Base64"
        if name in {"srn", "target_srn", "resource_srn"}:
            return "Srn"
        if "uuid format" in help_text.lower() or name in {"project_id", "organization_id"}:
            return "Uuid"
    return result


class Types:
    def __init__(self, names: set[str]):
        self.models: dict[str, Model] = {}
        self.names = set(names)
        self.seen: dict[tuple, str] = {}

    def record(self, schema: dict, node: dict, ref: str | None, fallback: str,
               build: bool, depth: int) -> str:
        require(depth <= 32, "model nesting limit")
        label = referenced_name(ref or "", fallback)
        identity = (label, fingerprint(node), build)
        if identity in self.seen:
            return self.seen[identity]
        if label in self.names:
            label += "Input" if build else "Output"
        if label in self.names:
            label += fingerprint(node)[:10]
        require(label not in self.names and len(label) < 160, f"ambiguous model {label}")
        self.seen[identity] = label
        self.names.add(label)
        model = Model(label, (ref or fallback).split("/")[-1], builder="object" if build else None)
        self.models[label] = model
        self.properties(model,schema,node,build,set(),depth+1)
        return label

    def kind(self, schema: dict, raw: dict, name: str, parent: str, build: bool,
             depth: int, description: str = "") -> Type:
        require(depth <= 32, "schema nesting limit")
        node, ref, nullable = unwrap(schema, raw)
        text = description or raw.get("description", node.get("description", ""))
        options = dict(optional=nullable, pattern=node.get("pattern"),
                       minimum=size(node, "minimum", "minLength", "minItems"),
                       maximum=size(node, "maximum", "maxLength"),
                       choices=tuple(node.get("enum", [])))
        require(all(isinstance(x, str) for x in options["choices"]), "non-string enum")
        if node["type"] == "array":
            item = self.kind(schema,node["items"],name.removesuffix("s"),parent,build,depth+1)
            return Type("List", nested=item, **options)
        if node["type"] == "object":
            if node.get("additionalProperties"):
                additional = node["additionalProperties"]
                require(not node.get("properties") and isinstance(additional,dict),
                        f"review map {parent}.{name}")
                item = self.kind(schema,additional,name,parent,build,depth+1)
                return Type("Map", nested=item, **options)
            target = self.record(schema,node,ref,parent+pascal(name),build,depth)
            return Type("Object", nested=target, **options)
        return Type(base_type(node,name,text),**options)

    def properties(self, model: Model, schema: dict, node: dict, build: bool, extra: set,
                   depth: int = 0):
        properties = node.get("properties", {})
        needed = set(node.get("required", [])) | extra
        if build:
            needed.update(name for name, field in properties.items() if field.get("x-python-required"))
        require(needed <= properties.keys(), f"absent requirement: {model.name} {needed-properties.keys()}")
        groups = {}
        for name, raw in properties.items():
            value = self.kind(schema,raw,name,model.name,build,depth+1)
            model.append(Property(name,"Body",value,name in needed,raw.get("description", "")))
            if group := raw.get("x-one-of"):
                groups.setdefault(group,[]).append(name)
        alternatives = node.get("allOf",[])
        if "oneOf" in node:
            alternatives = [*alternatives, {"oneOf":node["oneOf"]}]
        for clause in alternatives:
            require(set(clause) == {"oneOf"}, "unsupported conjunction")
            members = []
            for part in clause["oneOf"]:
                require(set(part)=={"required"} and len(part["required"])==1,"unsupported oneOf")
                members.extend(part["required"])
            require(set(members) <= properties.keys() and members, "dangling oneOf")
            model.mandatory.append(members)
        model.groups.extend(names for names in groups.values() if len(names)>1)
        model.money = set(properties) == {"currency_code","units","nanos"}
