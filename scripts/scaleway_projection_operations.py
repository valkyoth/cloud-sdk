"""Bind every admitted operation to a checked representation, not just a count."""
from __future__ import annotations

from check_scaleway_coverage import MODES
from check_scaleway_routes import locations
from scaleway_catalog.decisions import REQUIRED
from scaleway_catalog.project import Call
from scaleway_catalog.schema import Type
from scaleway_compatibility import require
from scaleway_control_wire import file_modes, query_plan
from scaleway_field_graph import pointer
from scaleway_ownership import locality, operation_key, owner
from scaleway_pagination import deref, profile
from scaleway_projection_fields import Fields, shape
from scaleway_required import required_fields
from scaleway_risk import effect
from scaleway_supplement_types import ANNOTATION

JSON = "application/json"
RAW_GET = "instance/v1/Api/GetServerUserData"
RAW_SET = "instance/v1/Api/SetServerUserData"
# The local final-status sets are narrower than SDK wildcards. A 202 is
# pending, never evidence of a finished operation.
SUCCESS = {
    ("200", JSON): ("Json200", [200]),
    ("201", JSON): ("Json201", [201]),
    ("204", None): ("Empty204", [204]),
    ("2XX", JSON): ("Json2xx", [200, 201]),
    ("2XX", None): ("Empty2xx", [200, 204]),
}
EMPTY = {"type": "object"}


def bridge(node: dict) -> dict:
    """A retained original alone is insufficient if the mapped field lost constraints."""
    proof = node[ANNOTATION]
    source, change = proof["original"], proof["change"]
    expected = source.copy()
    if change == "base64":
        require(source["type"] in ("string", ["string", "null"]), "base64 non-string")
        expected["contentEncoding"] = "base64"
    elif change == "items":
        require(source["type"] == ["array", "null"] and "items" not in source, "overridden item")
        expected["items"] = {"type": "string"}
    elif change == "point":
        expected["x-time-series-point"] = True
    elif change == "scalar":
        value = source["properties"]["value"]
        require(source == {"type": "object", "properties": {"value": value},
                           "x-properties-order": ["value"]}, "non-trivial scalar wrapper")
        expected = value | {"type": [value["type"], "null"]}
        if value["type"] == "string":
            expected["contentEncoding"] = "base64"
    else:
        require(change in {"map", "open-map"} and source.get("additionalProperties", True) is True,
                "unexpected type evidence")
        (name, value), = expected.pop("properties").items()
        require(name.startswith("<") and name.endswith(">"), "unattributed dictionary")
        if change == "open-map":
            require(name == "<fieldKey>" and value == EMPTY, "unreviewed open map")
            value = value | {"x-open-json": True}
        elif value.get("type") == ["array", "null"] and "items" not in value:
            value = value | {"items": {"type": "string"}}
        elif name == "<user_dataKey>":
            value = value | {"contentEncoding": "base64"}
        expected["additionalProperties"] = value
    require(node == expected | {ANNOTATION: proof}, f"lossy {change} projection")
    return source


def original(mapped):
    """Undo only attributed type bridges, not arbitrary fields or annotations."""
    if isinstance(mapped, list):
        return [original(item) for item in mapped]
    if not isinstance(mapped, dict):
        return mapped
    if ANNOTATION in mapped:
        return bridge(mapped)
    return {k: original(v) for k, v in mapped.items()}


def content(schema: dict, envelope: dict, where: str) -> tuple[str | None, dict]:
    require("$ref" not in envelope or set(envelope) == {"$ref"}, f"{where}: envelope reference sibling")
    env = deref(schema, envelope)
    require(not env.get("headers") and set(env) <= {"content", "description", "required", "headers"},
            f"{where}: unhandled envelope or header")
    variants = env.get("content", {})
    require(len(variants) <= 1, f"{where}: unhandled media variants")
    if not variants:
        return None, {}
    media, = variants
    require(set(variants[media]) == {"schema"}, f"{where}: unsupported media encoding")
    return media, variants[media]["schema"]


def parameters(a: Fields, call: Call, item: dict, op: dict, query: dict) -> list:
    model = call.model
    keys = []
    for value in [*item.get("parameters", []), *op.get("parameters", [])]:
        require("$ref" not in value or set(value) == {"$ref"}, f"{a.key}: parameter reference sibling")
        p = deref(a.schema, value)
        name, place = p["name"], p["in"]
        address = f"request/{place}/{pointer(name)}"
        attributes = {k for k in p if not k.startswith("x-")}
        require(attributes <= {"name", "in", "description", "schema", "required", "style", "explode",
                               "deprecated", "example", "allowReserved"}
                and place in {"path", "query"} and p.get("explode", True) is True
                and p.get("style", "form") == "form" and not p.get("allowReserved"),
                f"{a.key}: unsupported parameter {address}")
        required = p.get("required", False)
        require(type(required) is bool and (place != "path" and not p.get("x-python-required") or required),
                f"{a.key}: optional path or required SDK parameter")
        if place == "path" and name in {"region", "zone"}:
            node, _, null = shape(a.schema, p["schema"], address)
            require(not null and node["type"] == "string" and name == call.wire["locality"]
                    and node.get("enum", call.places) == call.places
                    and not set(node).intersection({"pattern", "format"})
                    and all(node.get("minLength", 0) <= len(place) <= node.get("maxLength", 128)
                            for place in call.places),
                    f"{a.key}: unbound locality")
            a.add(address, kind="Locality", axis=name, places=call.places, presence="schema")
            a.counts["localities"] += 1
            a.counts["locality." + name] += 1
            continue
        keys.append((place.title(), name))
        require(any(f.where == place.title() and f.name == name for f in model.fields),
                f"{a.key}: missing {address}")
        csv = place == "query" and name in query["csv"]
        a.member(model, address, name, place.title(), "schema" if required else "", p["schema"],
                 p.get("description", ""), "Csv" if csv else "")
        if place == "query":
            require((name in query["repeated"]) == (a.rows[address]["kind"] == "List"),
                    f"{a.key}: query collection encoding changed")
            a.counts["repeated_queries"] += int(name in query["repeated"])
    return keys


def request(a: Fields, call: Call, op: dict, params: list, query: dict, sdk: set[str]) -> dict:
    model = call.model
    media, raw = content(a.schema, op.get("requestBody", {}), a.key + " request")
    require(("requestBody" in op) == bool(media), f"{a.key}: incomplete request envelope")
    if media:
        require(deref(a.schema, op["requestBody"]).get("required") is True
                and call.wire["method"] not in {"GET", "HEAD"}, f"{a.key}: optional or read body")
    policy = set(REQUIRED.get(a.key, "").split())
    params = list(params)
    node = EMPTY
    if a.key == RAW_SET:
        require(media == "*/*" and raw == {"type": "string", "format": "binary"}
                and call.body == "Binary", f"{a.key}: raw input policy")
        params.append(("Raw", "bytes"))
        fields = [f for f in model.fields if f.where == "Raw"]
        require(len(fields) == 1 and fields[0].kind == Type("Binary") and fields[0].required,
                f"{a.key}: missing mandatory raw bytes")
        a.add("request/raw", kind="Binary", local_media="text/plain", source_media=media,
              model=model.name, symbol=fields[0].prop, presence="schema", rust_type="sdk::Bytes")
        a.counts["raw_input"] += 1
    elif media == JSON:
        node, _, null = shape(a.schema, raw, a.key)
        require(not null and call.body == "Json", f"{a.key}: request representation")
    else:
        require(media is None and call.body == "None", f"{a.key}: request media {media}")
    a.counts["request." + call.body] += 1
    a.object(model, node, "request/body", "request", None, "", parameters=params,
             query=query, policy=policy, sdk=sdk)
    return dict(body=call.body, media=media, local_media="text/plain" if call.body == "Binary" else media)


def response(a: Fields, call: Call, op: dict, files: dict) -> dict:
    statuses = op["responses"]
    require(len(statuses) == 1 and sorted(statuses) == call.wire["responses"],
            f"{a.key}: missing, extra or changed status")
    status, = statuses
    address = f"response/{status}"
    media, raw = content(a.schema, statuses[status], a.key + " " + address)
    require((status, media) in SUCCESS, f"{a.key}: unsupported reply {status} {media}")
    reply, codes = SUCCESS[status, media]
    local = [media] if media else []
    ref, node, fallback = None, EMPTY, "Empty"
    if a.key == RAW_GET:
        require(status == "200" and media == JSON and files == {"200": "raw"}
                and raw.get("$ref") == "#/components/schemas/scaleway.std.File",
                f"{a.key}: unreviewed raw output")
        file = deref(a.schema, raw)
        require(file.get("type") == "object" and file.get("properties") == {
            k: {"type": "string"} for k in ("name", "content_type", "content")}
                and set(file) <= {"type", "properties", "x-properties-order"},
                f"{a.key}: changed raw File bridge")
        reply, fallback = "Binary200", "RawUserData"
        local = ["text/plain", "application/octet-stream"]
        a.add(address + "/raw", kind="Binary", accessor="with_user_data",
              replaces=sorted(file["properties"]))
        a.counts["raw_output"] += 1
    elif media == JSON:
        node, ref, null = shape(a.schema, raw, a.key)
        require(not null, f"{a.key}: nullable response root")
        fallback = call.model.name + "Response"
    require(call.reply == reply, f"{a.key}: expected {reply}, found {call.reply}")
    require(call.output in a.models, f"{a.key}: missing output {call.output}")
    a.object(a.models[call.output], node, address + "/body", None, ref, fallback)
    a.counts["reply." + reply] += 1
    a.counts["source_response." + (media or "empty")] += 1
    a.counts["source_status." + status] += 1
    for code in codes:
        a.counts[f"admitted_status.{code}"] += 1
    return dict(status=status, media=media, local_media=local, final=codes, reply=reply)


def audit(entry: dict, schema: dict, row: dict, call: Call, models: dict, source: dict) -> tuple[Fields, dict]:
    key = operation_key(entry, row)
    path, method = row["path"], row["method"]
    item = schema["paths"][path]
    op = item[method.lower()]
    ordinary = {k for k in op if not k.startswith("x-")}
    require(ordinary <= {"operationId", "responses", "security", "parameters", "summary",
                         "tags", "description", "requestBody", "deprecated"},
            f"{key}: unrepresented operation attribute")
    wire = call.wire
    require(entry["disposition"] == "supported" and entry["interface"] != "OpenaiApi"
            and key == wire["id"] and wire["disposition"] == "supported"
            and call.model.name == op["operationId"] == row["operation_id"]
            and wire["path"] == path and wire["method"] == method
            and wire["locality"] == locality(path)
            and wire["source"] == entry["schema_url"]
            and wire["deprecated"] == row["deprecated"]
            and wire["owner"] == owner(entry, row)
            and wire["required_modes"] == list(MODES)
            and (wire.get("stability") == "experimental") == bool(entry.get("experimental")),
            f"{key}: operation identity or eligibility mismatch")
    require(wire["authority"] == "api.scaleway.com" and wire["auth"] == "X-Auth-Token"
            and op.get("servers", item.get("servers", schema["servers"])) == [{"url": "https://api.scaleway.com"}]
            and op.get("security", schema.get("security")) == [{"scaleway": []}]
            and schema["components"]["securitySchemes"] == {
                "scaleway": {"type": "apiKey", "in": "header", "name": "X-Auth-Token"}},
            f"{key}: authority or authorization mismatch")
    require(wire["progress"] == profile(source, row, ai=False)
            and call.places == locations(path, item, op)
            and wire["effect"] == call.risk == effect(entry, source, row, source["paths"][path][method.lower()]),
            f"{key}: routing, effect or pagination mismatch")
    a = Fields(key, schema, models)
    query = query_plan(entry, schema, row)
    params = parameters(a, call, item, op, query)
    if "x-exactly-one-query" in op:
        group = op["x-exactly-one-query"]
        require(group and all(("Query", name) in params for name in group),
                f"{key}: dangling required query choice")
        query["mandatory"].insert(0, group)
    body = request(a, call, op, params, query, required_fields(entry, schema, row, op))
    reply = response(a, call, op, file_modes(entry, schema, row))
    a.counts["operations"] += 1
    a.counts["experimental"] += int(bool(entry.get("experimental")))
    a.counts["deprecated"] += int(row["deprecated"])
    a.counts["paginated"] += int("style" in wire["progress"])
    a.counts["excluded_sdk_queries"] += len(query["excluded_sdk"])
    return a, dict(id=key, owner=wire["owner"], request=body, response=reply,
                   model=call.model.name, output=call.output, method=method, path=path,
                   excluded_sdk=query["excluded_sdk"], fields=a.rows,
                   choices={name: dict(mandatory=models[name].mandatory, exclusive=models[name].groups)
                            for name in sorted(a.visited) if models[name].mandatory or models[name].groups})
