#!/usr/bin/env python3
"""Fill reviewed Scaleway control schema gaps without changing C1/C3 source evidence."""

from __future__ import annotations

import argparse
from collections import Counter
from copy import deepcopy
from dataclasses import dataclass
import re
import subprocess
import sys

from scaleway_clients import PINS
from scaleway_compatibility import require
from scaleway_control_wire import body_groups, file_modes, query_plan
from scaleway_field_graph import canonical, fingerprint, operation_graph
from scaleway_inventory import METHODS, check_references, load_json
from scaleway_ownership import operation_key
from scaleway_source_fetch import InventoryError
from scaleway_supplement_sdk import Evidence, Types


ANNOTATION = "x-scaleway-type-evidence"
# An SDK JSONObject is a string-keyed object. Only the *value* may be arbitrary JSON.
OPEN = {
    ("functions", "v1beta1", "args"): {"Cron", "CreateCron", "UpdateCron"},
    ("containers", "v1beta1", "args"): {"Cron", "CreateCron", "UpdateCron"},
    ("iot", "v1", "data"): {"TwinDocument", "PutTwinDocument", "PatchTwinDocument"},
    ("audit_trail", "v1alpha1", "request_body"): {"Event"},
}
BYTE_NAMES = {
    "instance": {"content"}, "transactional_email": {"content"},
    "secret_manager": {"data"},
    "key_manager": {"associated_data", "ciphertext", "data", "digest", "external_mu", "import_token",
                    "key_material", "msg", "plaintext", "public_key", "salt", "signature"},
}
WRAPPERS = {
    "google.protobuf.BytesValue": ("*[]byte", {"type": "string"}),
    "google.protobuf.FloatValue": ("*float32", {"type": "number", "format": "float"}),
    "google.protobuf.DoubleValue": ("*float64", {"type": "number", "format": "double"}),
}


@dataclass(frozen=True)
class Field:
    """One physical declaration, not one copy per reference to the declaration."""

    parent: str
    name: str
    request: bool
    path: tuple
    node: dict
    change: str


def _change(entry: dict, parent: str, name: str, node: dict) -> str:
    require(isinstance(node, dict) and node and ANNOTATION not in node and "x-open-json" not in node,
            f"unknown or previously enriched schema: {parent}.{name}")
    if "$ref" in node:
        return ""
    kind = node.get("type")
    if kind is None:
        branches = node.get("oneOf", node.get("anyOf"))
        require(isinstance(branches, list) and len(branches) == 2 and branches[1] == {"type": "null"},
                f"untyped schema: {parent}.{name}")
        return ""
    if isinstance(kind, list):
        require(len(kind) == 2 and kind[1] == "null", "unknown nullable type")
        kind = kind[0]
    if kind == "array":
        if parent == "scaleway.std.TimeSeries.Point" and not name:
            require(node["items"] == {"oneOf": [{"type": "string", "format": "date-time"}, {"type": "number"}]},
                    "unreviewed time series tuple")
            return "point"
        return "" if "items" in node else "items"
    if kind == "object":
        props = node.get("properties", {})
        extra = node.get("additionalProperties", False)
        require(isinstance(props, dict) and isinstance(extra, (dict, bool)), "unknown object constraints")
        if parent in WRAPPERS and not name:
            require(node == {"type": "object", "properties": {"value": WRAPPERS[parent][1]},
                             "x-properties-order": ["value"]}, "unexpected protobuf wrapper")
            return "scalar"
        if any(k.startswith("<") for k in props):
            require(len(props) == 1 and re.fullmatch(r"<(?:key|\w+Key)>", next(iter(props)))
                    and ("additionalProperties" not in node or extra is True)
                    and not node.get("required"), f"ambiguous map: {parent}.{name}")
            return "map"
        require(extra is not True and not (props and isinstance(extra, dict)),
                f"untyped or mixed map: {parent}.{name}")
        return "empty" if not props and extra is False else ""
    if kind == "string" and "contentEncoding" not in node:
        if parent == "scaleway.std.File":
            # The handwritten Instance v1 route returns raw data, not an ScwFile.
            if name == "content" and entry["family"] != "instance":
                return "base64"
        elif name in BYTE_NAMES.get(entry["family"], set()):
            return "base64"
    return ""


def _fields(entry: dict, schema: dict):
    """Scan schema positions, never examples, prose or arbitrary extension dictionaries."""
    def shape(parent, name, request, path, node, depth=0):
        require(depth <= 64, "schema nesting limit")
        change = _change(entry, parent, name, node)
        if change:
            yield Field(parent, name, request, path, node, change)
            return
        if "properties" in node:
            body_groups(node)
        for key, prop in node.get("properties", {}).items():
            yield from shape(parent, key, request, path + ("properties", key), prop, depth + 1)
        for key in ("additionalProperties", "items"):
            if key in node and not (key == "additionalProperties" and node[key] is False):
                yield from shape(parent, name, request, path + (key,), node[key], depth + 1)
        for key in ("anyOf", "oneOf", "allOf"):
            for i, part in enumerate(node.get(key, [])):
                if key == "allOf" and set(part) == {"oneOf"} and all(
                        set(arm) == {"required"} for arm in part["oneOf"]):
                    continue
                if "required" not in part or len(part) != 1:
                    yield from shape(parent, name, request, path + (key, i), part, depth + 1)

    def visit(parent, path, value, depth=0):
        require(depth <= 64, "envelope nesting limit")
        if isinstance(value, list):
            for i, child in enumerate(value):
                yield from visit(parent, path + (i,), child, depth + 1)
        elif isinstance(value, dict):
            for key, child in value.items():
                if key == "schema":
                    yield from shape(parent, "", "requestBody" in path, path + (key,), child)
                elif not key.startswith("x-") and key not in {"examples", "example", "default"}:
                    yield from visit(parent, path + (key,), child, depth + 1)

    for section, group in schema.get("components", {}).items():
        if section == "schemas":
            for model, node in group.items():
                yield from shape(model, "", False, ("components", section, model), node)
        else:
            yield from visit(section, ("components", section), group)
    for path, item in schema["paths"].items():
        for key, op in item.items():
            parent = op["operationId"] if key in METHODS else path
            yield from visit(parent, ("paths", path, key), op)


def _map_value(entry: dict, field: Field, proof: Evidence, types: Types) -> tuple[dict, str]:
    placeholder, original = next(iter(field.node["properties"].items()))
    value = deepcopy(original)
    if placeholder == "<fieldKey>":
        parent = field.parent.split(".")[-1]
        allowed = OPEN.get((entry["family"], entry["version"], field.name), set())
        require(entry["interface"] == "Api" and parent in allowed and proof.kind == "*scw.JSONObject"
                and value == {"type": "object"}, "unreviewed dynamic JSON field")
        value["x-open-json"] = True
        return value, "open-map"

    kind = proof.kind.removeprefix("*")
    require(kind.startswith("map[string]"), "non-string-keyed SDK map")
    item = kind.removeprefix("map[string]")
    shape = {k: v for k, v in value.items() if k != "description"}
    if item == "*[]string":
        if "$ref" in shape:
            require(shape == {"$ref": "#/components/schemas/scaleway.std.StringsValue"},
                    "unreviewed SDK string list map")
        else:
            require(shape == {"type": ["array", "null"]}, "non-nullable list in nullable SDK map")
            value["items"] = {"type": "string"}
    elif item == "[]byte":
        require(entry["family"] == "k8s" and field.name == "user_data" and shape == {"type": "string"},
                "unreviewed byte map")
        value["contentEncoding"] = "base64"
    elif item == "string":
        require(shape == {"type": "string"}, "SDK string map mismatch")
    elif item == "uint32":
        require(shape == {"type": "integer", "format": "uint32"}, "SDK counter map mismatch")
    else:
        prefix = "#/components/schemas/"
        ref = shape.get("$ref", "")
        component = ref.removeprefix(prefix)
        local = re.sub(r"^scaleway\.[^.]+\.v[a-z0-9]+\.", "", component).replace(".", "")
        require(set(shape) == {"$ref"} and ref.startswith(prefix) and component in types.shapes
                and local.lower() == item.removeprefix("*").lower(), "SDK nested map type mismatch")
    return value, "map"


def _replacement(entry: dict, schema: dict, field: Field, types: Types) -> dict:
    result = deepcopy(field.node)
    change = field.change
    if change == "point":
        require(types.package.has_timeseries, "unverified time series bridge")
        annotation = {"source": "https://github.com/scaleway/scaleway-sdk-js/blob/"
                      + PINS["js"][0] + "/packages/client/src/scw/custom-marshalling.ts#L74",
                      "basis": "tuple-bridge", "declaration": "unmarshalTimeSeriesPoint"}
        result["x-time-series-point"] = True
    elif change == "scalar":
        kind, scalar = WRAPPERS[field.parent]
        annotation = types.wrapper(field.parent, kind, schema).annotation()
        result = scalar | {"type": [scalar["type"], "null"]}
        if kind == "*[]byte":
            result["contentEncoding"] = "base64"
    else:
        proof = types.field(field.parent, field.name, field.request)
        annotation = proof.annotation()
        if change == "map":
            value, change = _map_value(entry, field, proof, types)
            del result["properties"]
            result["additionalProperties"] = value
        elif change == "items":
            require(result["type"] == ["array", "null"] and
                    (proof.kind in {"*[]string", "[]string"} or
                     (field.parent == "scaleway.std.StringsValue" and proof.kind == "map[string]*[]string")),
                    "unsupported missing list element type")
            result["items"] = {"type": "string"}
        else:
            require(change == "base64" and proof.kind in {"[]byte", "*[]byte"}, "unknown byte string")
            result["contentEncoding"] = "base64"
    result[ANNOTATION] = annotation | {"change": change, "original": deepcopy(field.node)}
    return result


def _label(entry: dict) -> str:
    label = "/".join(entry[k] for k in ("family", "version", "interface"))
    return label + ("#experimental" if entry.get("experimental") else "")


def _project(entry: dict, schema: dict) -> tuple[dict, str | None]:
    fields = list(_fields(entry, schema))
    if not fields:
        return schema, None
    require(len(fields) <= 512, "supplement declaration count exceeded")
    types = Types(entry, schema)
    result = schema
    reviewed = []
    for field in fields:
        if field.change == "empty":
            types.empty(field.parent, field.request)
            replacement = field.node
        else:
            replacement = _replacement(entry, schema, field, types)
            if result is schema:
                result = deepcopy(schema)
            parent = result
            for part in field.path[:-1]:
                parent = parent[part]
            parent[field.path[-1]] = replacement
        reviewed.append([list(field.path), field.parent, field.change, replacement])
    check_references(result)
    return result, fingerprint([_label(entry), entry["schema_url"], sorted(reviewed, key=canonical)])


def enriched(entry: dict, schema: dict) -> dict:
    """Return a generator-only projection of an original C3 schema. Never alter its input."""
    if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
        return schema
    updated, digest = _project(entry, schema)
    key = _label(entry)
    require(digest == REVIEWED.get(key), f"Scaleway type gaps need review: {key}")
    return updated


# Canonical bindings of reviewed physical addresses, originals, and projections.
# A changed source never admits a new dynamic value merely by matching its name.
REVIEWED = {
    "account/v3/ContractApi": "a23fb41888b426ea19ae3118efc06a4407bdab7627db0057ad08037a501bb6c8",
    "apple_silicon/v1alpha1/Api": "24671504bd8268dd9c1f74e9a5487536f8aeba2dc222964e59642f57708b671b",
    "apple_silicon/v1alpha1/PrivateNetworkApi": "00c0f14135a1902c88153bb9353a4fcd70eb3d9865fc876495b2cc7ddbea0c59",
    "audit_trail/v1alpha1/Api": "87690c182c3b027772afe3e05ee498b7756216178fd5be8ad928fd6febb1276c",
    "autoscaling/v1alpha2/Api": "7314f36ed337e821bd206374ab78faaa9b59c1835543a69092f83c63f7075ae5",
    "baremetal/v1/Api": "ee829de794441bece725e5f9d7fb2ac696653fabbee115e7b761fb107337a1fe",
    "baremetal/v3/PrivateNetworkApi": "ef9b43fb78feacde411a905cbc197dab71a95c3d869e1f80dd2c95d5432913fd",
    "billing/v2beta1/Api": "e7bbbcf29adde463177fadd0c0e7099e919a54d392b5a85af3e6cbf1ce3dd0ca",
    "block/v1/Api": "83f702955b10f376aaa2dc7a1f31c73cee84d6bb2eca17eee005fac9ea4ed974",
    "block/v1alpha1/Api": "d9568056b47f7b86efafdf1696c5114030caadb767ef639420522e445b9f9084",
    "cockpit/v1/RegionalApi": "f621730382b03e4ba995e4ad19a4cd12e10825c5ac0a7466684b29864aea4ec0",
    "containers/v1/Api": "2f27dbd42215b4857b595e5dbd3cbf6753e46c8e0b2c295cd641a709a2c2de08",
    "containers/v1beta1/Api": "e59b229ff47b1996db74bcd71fda04b5e13638e7101a38eda15a5415c90d8e66",
    "data_orchestrator/v1alpha2/Api": "45ba4f9715620810b1f5fd95f690cdd877c00d2076cd74af7d48e7b9a7d5239f",
    "dataviz/v1alpha1/Api#experimental": "15335efab42912396fc4ada22a931dcec753d5b46262d1465763551ff287c578",
    "datawarehouse/v1beta1/Api": "ecefd5b14bacd6e4c705464592787d683b1f2b1728f4f18aca0978b5ad310051",
    "dedibox/v1/Api": "ab3b30448706529aad69973781c88d63bb691ce291516ab5f1beefbb4ccce56e",
    "dedibox/v1/RpnV2Api#experimental": "82c0c33d07e013aa6030b2f43b6d9055b017e5327d2c07265feb0c0e713b1998",
    "domain/v2beta1/Api": "ab731fed44bff828e1a487120448c766f5f3cc58e44b322b63cebf4cac9b5a7e",
    "domain/v2beta1/RegistrarApi": "2f0652532af7fbb44e93372a20018f39c2fc8b088730622445b94013203a8866",
    "edge_services/v1beta1/Api": "c6c4af4e287b85ee9cd9217a791a4ab003651ad7b545a9dc3af6b1727e614027",
    "environmental_footprint/v1alpha1/UserApi": "217e4822c6479f6536f840380a161f54761aa8a95942461ef05caa9b488bc892",
    "file/v1alpha1/Api": "28935d9f24dbb8dde37710e013335363c590f3b328a8c10c2bb4c381f38b50f2",
    "flexible_ip/v1alpha1/Api": "ce3d8a73465920a965e13ddbe99f54d907302681553dc3bd49316682db62cff7",
    "functions/v1beta1/Api": "1a3fa37ab9d729ab94e444ca7e4d2a7a3c7a0ee7fde00c654723539766b42a09",
    "iam/v1alpha1/Api": "0542903f83f6908438349a8395db23519f927d0e7c7473239f5f5e24f98ec000",
    "inference/v1/Api": "1f80363041e1834cc29059a058b47abcb22cf5f90825f3afe1f93026c256e1ab",
    "instance/v1/Api": "09a639388a756301ce94bb2d2e0de9acd61575708f6fc93efa7b94d14bc11140",
    "instance/v2alpha1/Api": "833863cddad32faac1d17a8b2e3dca8581ddc2f08ef981c2c30b95d3a8630fc6",
    "instance/v2alpha1/Api#experimental": "dfbe79b92ee3d001e77a342f1f81eb51d3aa2b949b7ac1e8c1a813abb8fe8d09",
    "instance/v2alpha1/VolumeApi": "3f0939b80241989039baa316832c7bf880bd3df262b11eecd3bfd8d389213f75",
    "interlink/v1beta1/Api": "59a682d28c1acc069e7aca3e18defb6688a7c127c58d75720ae41c4c6737ab88",
    "iot/v1/Api": "dbca3c5301cde4dd488659c813470cac3e076c2a6c863361139ddb29cdda2379",
    "ipam/v1/Api": "13a3075dc741ec9760c4d65c7f48dc6385320ef80ccb5adc393835a385ff3c07",
    "k8s/v1/Api": "31ed8c2313c1910e9665262949c4138ed01ec590e9b0fff915d49be6b12242ea",
    "kafka/v1alpha1/Api": "3df1dd2c4cd2d4bd8840dee2f1e3eb90d1a5d5ddf348d19f92cbab558b9a7baa",
    "key_manager/v1alpha1/Api": "370ec9a7ffd133a6387e5a2c5871685cd10fe2b4b2179c4424df2618e8c92142",
    "lb/v1/ZonedApi": "9eccd45472f8684e55a6de8e5f1f834a8f2453e9b7cda4862fc49e22392251f6",
    "lb/v1/ZonedApi#experimental": "220b18b918fcc86e300e3aeb5074f8c688d55e68ae2d097ab961f00c6c9486f1",
    "mailbox/v1alpha1/Api": "a24812d9cfe58933bc3e14f97e9a622fafbfa4c7f881819bbe18d7b1d06769c6",
    "messageq/v1alpha1/Api": "703d8780077d792d49c16346c061cafea5192f7880f4848e6c02be4dc41ed707",
    "mongodb/v1/Api": "b6c044dd7ac79cc04f04de25980ac05156e9e4503242c2e2c09f8f9ead2cc322",
    "mongodb/v1alpha1/Api": "323d058e4f61f2c4379032ceb727a00b4abc1f6eb9f09805bc48bed8785752de",
    "partner/v1/Api": "487eddee1dd7db17401c7932f628a2f3cdd706f2b3380d27462ece4cc34ed979",
    "product_catalog/v2alpha1/PublicCatalogApi": "9cca3be0ddc1933366e6af8b93a07b2a2510e20512ea30d2f0b91bfe0efd71db",
    "qaas/v1alpha1/Api": "b1ade8468fc1654231629c483ed6ca0f984b594e08d9604838ff2c1b0a8e0868",
    "rdb/v1/Api": "7655c56ec1dc9f4e40442d3e96a3e31797ee9d849e191794d12c533a41af788d",
    "redis/v1/Api": "082ca2e8f99d250dbb5fb33caf3ab91dccdd828dadf831440530583331ee8baa",
    "s2s_vpn/v1alpha1/Api": "6e35e26e98e7694948d7638e8a62ab278e7052a8e1cbcddd858a025943c3d675",
    "searchdb/v1alpha1/Api": "de9802174e1d491469d2f585910e14357792cbf0ce17ad1a78ce9f0651aeda96",
    "secret_manager/v1beta1/Api": "6d7a8576fc9c3bd20c88e66fc4e339f6ed57656ac7ddfdb18417acf75af47c54",
    "secret_manager/v1beta1/Api#experimental": "b4da27844f7ef60e746de980999cadfb2c298216a45b07ad79c8778fa98c257e",
    "serverless_jobs/v1alpha1/Api": "ae24134e898fed61f70c88d01dc66e18bb8999c8ae26b755c994e96a6c82031b",
    "serverless_jobs/v1alpha2/Api": "a79a71a77ca74708a1f5d79744d94d47aa380ce799f36c4ba0daf2d3af701c5e",
    "serverless_sqldb/v1alpha1/Api": "088091a3a0c07ca75c7d0771614eed09f2f0ffff1ed65b218addfab950cbc1ad",
    "transactional_email/v1alpha1/Api": "6371ac146dfb5e67356c22517bba9c4b0706f11edabcaf264f4e972ba7fff72e",
    "vpc/v2/Api": "692c869b8ade451b5cf9b33d27ac2bac8a469e6a1f6d172ad8844691b227428a",
    "vpc/v2/Api#experimental": "0af5bac4ae7e551abf91bad5eed994a872fee504c1f98fd5dba6b832f0f83ef9",
    "vpc_gw/v2/Api": "442932787c7064ac36a4bf31db57cc45541fced3fda77e18a60d4c0656e6cfc3",
    "webhosting/v1/BackupApi": "c5d51bea88e3f0ef9c70fb12f29d950222dbd567f71e553be4583cdb195bed32",
    "webhosting/v1/HostingApi": "647c919de7c31cfef368d9dc128fd37e0b0e9827f9ded378e05ce26cb27a42a2",
    "webhosting/v1/WebsiteApi": "2ac82223566353e5ebba59b9f1b00bfd2925b1d61e2ea447d892723def65e0dc",
}


def inspect_operation(schema: dict, row: dict) -> dict:
    """Inventory affected declarations reachable from this operation, including shared models."""
    graph = operation_graph(schema, row["path"], row["method"])
    objects = {k.rsplit("/properties/", 1)[0] for k in graph if "/properties/" in k}
    changes, empty = {}, []
    for key, node in graph.items():
        kind = node.get("type")
        if kind in ("array", ["array", "null"]):
            require(key + "/items" in graph, f"untyped array: {key}")
        if kind in ("object", ["object", "null"]):
            require(node.get("additionalProperties") is not True, f"untyped map: {key}")
            if node.get("x-open-json"):
                parent, _, name = key.rpartition("/")
                require(name == "additionalProperties" and
                        graph[parent].get(ANNOTATION, {}).get("change") == "open-map",
                        "unreviewed arbitrary JSON")
            elif key not in objects and key + "/additionalProperties" not in graph:
                empty.append(key)
        require("/properties/<" not in key, f"literal placeholder field: {key}")
        if ANNOTATION in node:
            changes[key] = node[ANNOTATION]["change"]
    return dict(changes=changes, empty=sorted(empty))


def inventory() -> dict[str, dict]:
    """Reconcile the complete non-OpenAI control scope and all reachable references."""
    from check_scaleway_coverage import LOCK, schemas

    rows, seen = {}, set()
    for entry, schema in schemas(load_json(LOCK.read_bytes())):
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            continue
        label = _label(entry)
        require(label not in seen, "duplicate control interface")
        seen.add(label)
        model = enriched(entry, schema)
        for row in entry["operations"]:
            key = operation_key(entry, row)
            require(key not in rows, f"duplicate control operation: {key}")
            rows[key] = dict(method=row["method"], path=row["path"], query=query_plan(entry, model, row),
                             files=file_modes(entry, model, row), **inspect_operation(model, row))
    require(REVIEWED.keys() <= seen and len(rows) == 1591, "control type scope changed")
    return rows


def main() -> int:
    from check_scaleway_inventory import build_parser

    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--list", action="store_true", help="emit canonical JSONL, including unaffected operations")
    mode.add_argument("--show", metavar="ID", help="show declaration addresses for a single operation")
    args = parser.parse_args()
    try:
        build_parser()
        rows = inventory()
        if args.show is not None:
            require(args.show in rows, "unknown control operation")
            print(canonical(dict(id=args.show, **rows[args.show])).decode("ascii"))
        elif args.list:
            for key, row in sorted(rows.items()):
                print(canonical(dict(id=key, **row)).decode("ascii"))
        else:
            changed = sum(bool(r["changes"]) for r in rows.values())
            totals = Counter(c for r in rows.values() for c in r["changes"].values())
            print(f"Scaleway types: {len(rows)} operations; {changed} affected")
            print(f"Reachable uses: {dict(sorted(totals.items()))}")
    except (OSError, ValueError, TypeError, IndexError, KeyError, AttributeError,
            RecursionError, subprocess.SubprocessError) as error:
        print(f"Scaleway types: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
