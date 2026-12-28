"""Reconcile the pinned Go generator's wire declarations with static Python SDK models."""

from __future__ import annotations

import ast
from dataclasses import dataclass
import re

import scaleway_sdk_ast as py
from scaleway_sdk_surface import key, media, ref, require, snake


@dataclass(frozen=True)
class Field:
    name: str
    kind: str
    tag: str
    omit: bool
    description: str


@dataclass
class Struct:
    fields: dict[str, Field]
    groups: list[list[str]]


def structure(body: str) -> Struct:
    """Parse only reachable declaration lines. No Go compilation, imports or reflection."""
    fields, comments, choices = {}, [], []
    for line in body.splitlines():
        if not line:
            continue
        if line.startswith("\t// "):
            note = line[4:]
            group = re.fullmatch(r"Precisely one of ([A-Za-z0-9_, ]+) must be set\.", note)
            if group:
                if group[1] not in choices:
                    choices.append(group[1])
            else:
                comments.append(note)
            continue
        match = re.fullmatch(r'\t(\w+)\s+(\S+) \x60json:"(-|[a-z0-9_]+)(,omitempty)?"\x60', line)
        require(match and match[1] not in fields, "unknown Go struct declaration")
        name, kind, tag, omit = match.groups()
        fields[name] = Field(name, kind, tag, bool(omit), " ".join(comments))
        comments.clear()
    groups = [part.split(", ") for part in choices]
    require(not comments and all(len(g) == len(set(g)) and set(g) <= fields.keys() for g in groups),
            "unaccounted Go field or union")
    return Struct(fields=fields, groups=groups)


def expected(kind: str) -> str:
    """Go is authoritative for signedness and precision, Python for interoperable spelling."""
    if kind.startswith("*"):
        return expected(kind[1:])
    if kind.startswith("[]"):
        return f"list[{expected(kind[2:])}]"
    if kind.startswith("map[string]"):
        return f"dict[str, {expected(kind[11:])}]"
    if kind in {"uint32", "uint64", "int32", "int64", "scw.Size"}:
        return "int"
    return {"scw.Money": "Money", "scw.File": "ScwFile", "scw.Region": "ScwRegion",
            "scw.Zone": "ScwZone", "time.Time": "datetime", "scw.Duration": "str",
            "string": "str", "net.IP": "str", "scw.IPNet": "str", "float32": "float"}.get(kind, kind)


def check_type(kind: str, annotation: str) -> None:
    base = annotation[9:-1] if annotation.startswith("Optional[") else annotation
    require(py.simple(expected(kind)) == py.simple(base), f"Go/Python type mismatch: {kind}, {annotation}")


def integer(kind: str) -> dict:
    signed = not kind.startswith("u")
    bits = int(kind.lstrip("uint"))
    limit = 2 ** (bits - int(signed))
    return dict(type="integer", format=kind, minimum=-limit if signed else 0, maximum=limit - 1)


def bridge(kind: str) -> dict:
    """Reviewed scaleway_core.bridge and scw/custom_types.go special JSON encodings."""
    if kind == "scw.Money":
        return {"type": "object", "required": ["currency_code", "units", "nanos"],
                "properties": {"currency_code": {"type": "string", "minLength": 3, "maxLength": 3},
                               "units": integer("int64") | {"x-python-type": "float"},
                               "nanos": dict(type="integer", format="int32", minimum=-999999999, maximum=999999999)},
                "x-sign-rule": "nanos must not have sign opposite to nonzero units"}
    require(kind == "scw.File", "unknown shared type")
    return {"type": "object", "required": ["name", "content_type", "content"],
            "properties": {"name": {"type": "string"}, "content_type": {"type": "string"},
                           "content": {"type": "string", "contentEncoding": "base64", "x-sensitive": True}}}


def object_shape(props: dict, required: list, groups: list) -> dict:
    schema = {"type": "object", "properties": props}
    if required:
        schema["required"] = required
    if groups:
        require(all(set(g) <= props.keys() for g in groups), "unknown one-of field")
        schema["allOf"] = [{"oneOf": [{"required": [name]} for name in g]} for g in groups]
    return schema


def sensitive(name: str) -> bool:
    # Non-exhaustive handling hints, never an allowlist for logging other fields.
    return name in {"password", "encrypted_password", "validation_key", "content", "raw", "file",
                    "recipients", "sms_phone_numbers", "email_addresses", "webhook_urls", "secret",
                    "single_sign_on_url", "next_page_token", "windows_rdp_password"}


class Models:
    """One package's declarations, with separate input/output graphs for shared types."""

    def __init__(self, package: str, text: str, client: py.Client):
        self.package, self.text, self.client = package, text, client
        self.structs = {}
        for match in re.finditer(r"^type (\w+) struct(?:\{\}$| \{\n(.*?)^}$)", text, re.M | re.S):
            require(match[1] not in self.structs, "duplicate Go type")
            self.structs[match[1]] = match[2] or ""
        self.enums = set(re.findall(r"^type (\w+) string$", text, re.M))
        self.known = {}
        self.definitions, self.pending = {}, {}

    def struct(self, name: str) -> Struct:
        require(name in self.structs, "unresolved Go type: " + name)
        return structure(self.structs[name])

    def enum(self, name: str) -> dict:
        if name not in self.known:
            constants = re.findall(r'^\t(\w+)\s+= ' + name + r'\("([^"]*)"\)$', self.text, re.M)
            default = re.search(r"func \(enum " + name + r"\) String\(\) string \{[^}]*return string\((\w+)\)",
                                self.text)
            listed = re.search(r"return \[\]" + name + r"\{([^}]+)}", self.text)
            values = [value for _, value in constants]
            require(constants and len(dict(constants)) == len(values) == len(set(values)) and listed
                    and default and default[1] in dict(constants) and values == re.findall(r'"([^"]+)"', listed[1])
                    and self.client.enum(name) == values, "inconsistent SDK enum: " + name)
            self.known[name] = dict(type="string", enum=values, default=dict(constants)[default[1]])
        return dict(self.known[name])

    def reference(self, kind: str, request: bool) -> dict:
        name = ("Input." if request else "") + kind
        if name not in self.definitions:
            self.pending[name] = (kind, request)
        return ref(name)

    def shape(self, kind: str, request: bool) -> dict:
        if kind.startswith("*"):
            return self.shape(kind[1:], request)
        if kind.startswith("[]"):
            return dict(type="array", items=self.shape(kind[2:], request))
        if kind.startswith("map[string]"):
            return dict(type="object", additionalProperties=self.shape(kind[11:], request))
        if kind in self.enums:
            return self.enum(kind)
        if kind in self.structs or kind in {"scw.Money", "scw.File"}:
            return self.reference(kind, request)
        if kind in {"uint32", "uint64", "int32", "int64", "scw.Size"}:
            return integer("uint64" if kind == "scw.Size" else kind)
        if kind == "bool":
            return {"type": "boolean"}
        if kind == "float32":
            return dict(type="number", format="float")
        if kind in {"scw.Region", "scw.Zone", "string"}:
            return {"type": "string"}
        formats = {"time.Time": "date-time", "net.IP": "ip", "scw.IPNet": "cidr", "scw.Duration": "scw-duration"}
        require(kind in formats, "unreviewed Go type: " + kind)
        return dict(type="string", format=formats[kind])

    def field(self, parent: str, field: Field, wire: str, annotation: str | None, *, request: bool) -> dict:
        if annotation is None:
            require(self.package == "instance/v1" and parent in {"Snapshot", "Volume"} and not request
                    and wire == "srn" and field.kind == "string" and field.omit,
                    f"unreviewed Go-only field: {parent}.{wire}")
        else:
            check_type(field.kind, annotation)
        node = self.shape(field.kind, request)
        if not request and field.kind.startswith("*"):
            node = {"anyOf": [node, {"type": "null"}]}
        node.update({"x-go-field": field.name, "x-go-type": field.kind,
                     "x-go-json": field.tag + (",omitempty" if field.omit else ""),
                     "x-python-type": annotation})
        if annotation is None:
            node["x-evidence"] = "go-only"
        if field.description:
            node["description"] = field.description
            if field.description.startswith("Deprecated:"):
                node["deprecated"] = True
        if sensitive(wire):
            node["x-sensitive"] = True
        if wire == "vlan" and request:
            require("min: 0." in field.description and "Max: 3967." in field.description,
                    "changed Dedibox VLAN bounds")
            node.update(minimum=0, maximum=3967)
        return node

    def obj(self, name: str, fields: dict, groups: list, annotations: dict, *, request: bool,
            mandatory: set | None = None) -> dict:
        """Cross-check the actual serializer; omit path/query fields from request objects."""
        props, required = {}, []
        for field in fields.values():
            wire = field.tag
            require(wire != "-" and wire not in props, "unbound or repeated JSON field: " + name)
            node = self.field(name, field, wire, annotations.get(wire), request=request)
            if request:
                py_required = (wire in mandatory if mandatory is not None
                               else not annotations[wire].startswith("Optional["))
                node["x-python-required"] = py_required
                if py_required or not field.omit:
                    required.append(wire)
            props[wire] = node
        require(set(annotations) <= props.keys(), "Python-only JSON fields: " + name)
        self.client.verify(name, set(annotations), groups, request=request)
        return object_shape(props, required, groups)

    def complete(self) -> dict:
        """Expand referenced components once, including empty structs and nested choices."""
        while self.pending:
            component, (name, request) = self.pending.popitem()
            require(len(self.definitions) < 512, "excessive component graph")
            if name in {"scw.Money", "scw.File"}:
                self.definitions[component] = bridge(name)
                continue
            self.definitions[component] = {}  # Break recursive references.
            declaration = self.struct(name)
            annotations = py.fields(self.client.model(name))
            groups = [[declaration.fields[g].tag for g in group] for group in declaration.groups]
            self.definitions[component] = self.obj(name, declaration.fields, groups, annotations, request=request)
        return self.definitions


def localities(text: str, receiver: str, place: str) -> list:
    """Read only the advertised locality set belonging to this specific Go receiver."""
    kind = place.title()
    match = re.search(r"^func \(s \*" + re.escape(receiver) + r"\) " + kind + r"s\(\) \[\]scw\." + kind +
                      r" \{\n\treturn \[\]scw\." + kind + r"\{([^}]+)}\n}", text, re.M)
    require(match, "missing SDK localities: " + receiver)
    names = []
    for value in match[1].split(", "):
        code = re.fullmatch(r"scw\." + kind + r"([A-Z][a-z])([A-Z][a-z]{2})([1-9]?)", value)
        require(code and bool(code[3]) == (place == "zone"), "unrecognized SDK locality")
        names.append("-".join(x.lower() for x in code.groups() if x))
    require(len(names) == len(set(names)), "duplicate SDK locality")
    return names


def path_fields(route: dict, body: str, call: py.Call) -> dict:
    tokens = re.findall(r"{(\w+)}", call.path)
    expression = body.split("\n\t\tPath:   ", 1)[1].splitlines()[0]
    names = re.findall(r"fmt\.Sprint\(req\.(\w+)\)", expression)
    guards = re.findall(r'if fmt\.Sprint\(req\.(\w+)\) == ""', body)
    require(key(route) == key(dict(method=call.method, path=call.path))
            and len(set(tokens)) == len(tokens) == len(names) and names == guards, "path guard mismatch")
    result = {}
    for go, wire in zip(names, tokens):
        # IPID is Go's spelling for ip_id in the zoned LB transfer.
        require(wire == ("ip_id" if go == "IPID" else snake(go)), "Go/Python path field mismatch")
        result[go] = wire
    return result


def query_fields(body: str, expected_keys: set) -> dict:
    pairs = re.findall(r'^\tparameter.AddToQuery\(query, "([a-z0-9_]+)", req\.(\w+)\)$', body, re.M)
    fields = {go: name for name, go in pairs}
    require(len(pairs) == len(expected_keys) == body.count("parameter.AddToQuery(") == len(fields)
            and set(fields.values()) == expected_keys and bool(fields) == ("Query:  query," in body),
            "Go/Python query mismatch")
    return fields


def parameter(models: Models, row: dict, parent: str, field: Field, place: str, wire: str, arg: tuple) -> dict:
    annotation, mandatory = arg
    require(field.tag in ("-", wire), "parameter tag mismatch: " + wire)
    node = models.field(parent, field, wire, annotation, request=True)
    required = mandatory or place == "path" or (
        not field.kind.startswith(("*", "[]")) and "default" not in node)
    param = {"in": place, "name": wire, "required": required, "schema": node, "x-python-required": mandatory}
    if place == "path":
        require(field.tag == "-" and node.get("type") in {"string", "integer"}, "unknown path type")
        if node["type"] == "string":
            node["minLength"] = 1
        if wire in {"region", "zone"}:
            require(field.kind == "scw." + wire.title(), "unknown locality type")
            node["enum"] = localities(models.text, row["receiver"], wire)
    elif node.get("type") == "array":
        param.update(style="form", explode=True)
    return param


def bindings(models: Models, row: dict, body: str, call: py.Call) -> dict:
    """Require agreement on request signature, placement, model names and serialized fields."""
    signature = re.match(r"func \(s \*\w+\) (\w+)\(req \*(\w+),", body)
    require(signature and signature[1] == row["operation_id"] and signature[1][0].isupper()
            and not call.function.name.startswith("_") and py.simple(signature[1]) == py.simple(call.function.name),
            "nonpublic or inconsistent SDK method")
    request = signature[2]
    args, py_query, groups, py_body, response = call.bindings()
    declaration = models.struct(request)
    source = py.fields(models.client.model(request))
    require(source == {k: v[0] for k, v in args.items()}, "Python request model differs from signature")
    path = path_fields(row, body, call)
    query = query_fields(body, py_query)
    pending = dict(declaration.fields)
    parameters = []
    for place, names in (("path", path), ("query", query)):
        for go, wire in names.items():
            require(go in pending and wire in args, "unbound request parameter: " + wire)
            parameters.append(parameter(models, row, request, pending.pop(go), place, wire, args[wire]))
    op = {"operationId": signature[1], "parameters": parameters, "security": [{"scaleway": []}],
          "x-go-request": request, "x-go-config-defaults": re.findall(r"s\.client\.GetDefault(\w+)\(\)", body),
          "x-python-method": call.receiver + "." + call.function.name, "x-sdk-stage": "experimental",
          "x-direct-http-support": "not-established"}
    require(body.count("scwReq.SetBody(") == body.count("scwReq.SetBody(req)") == int(py_body is not None),
            "Go/Python body placement mismatch")
    if py_body is None:
        require(not pending, "unbound body fields")
        options = [[query[k] for k in group] for group in declaration.groups]
        require(options == groups and len(options) <= 1, "query one-of differs")
        if groups:
            op["x-exactly-one-query"] = groups[0]
    elif py_body == "{}":
        require(not pending and not query, "unexpected empty action body")
        op["requestBody"] = dict(required=True, content=media(dict(type="object", additionalProperties=False)))
    else:
        require(py_body == models.client.model(request).name and not query, "request codec mismatch")
        choices = [[pending[k].tag for k in group] for group in declaration.groups]
        body_fields = {k: t for k, t in source.items() if k not in path.values()}
        schema = models.obj(request, pending, choices, body_fields, request=True,
                            mandatory={k for k, (_, required) in args.items() if required})
        op["requestBody"] = dict(required=True, content=media(schema))
    result = {"description": "SDK success; exact HTTP status unspecified"}
    types = re.findall(r"^\tvar resp ([\w.]+)$", body, re.M)
    if response == "None":
        require(not types and "s.client.Do(scwReq, nil, opts...)" in body, "unexpected SDK response model")
    else:
        require(len(types) == 1 and "s.client.Do(scwReq, &resp, opts...)" in body, "missing SDK response model")
        check_type(types[0], response)
        result["content"] = media(models.reference(types[0], False))
    op["responses"] = {"2XX": result}
    op["deprecated"] = ":deprecated" in (ast.get_docstring(call.function) or "")
    return op
