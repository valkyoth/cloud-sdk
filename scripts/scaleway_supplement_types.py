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
    "account/v3/ContractApi": "1f78085b4930b161652398646d691612497d582d5feb2bcaaf05850711f51df9",
    "apple_silicon/v1alpha1/Api": "67628eac337587dae3c9d88d24241e4d4420a8cf017cb8093f8727f6edc9faf6",
    "apple_silicon/v1alpha1/PrivateNetworkApi": "34af7c3979f859cfdebd9cd56e92618b08ddd0ae48d5c04646786d9deefe4a25",
    "audit_trail/v1alpha1/Api": "38fd281e280eff76d40ba616c37c659d27fa44d71caa531d69237a28dd601b9a",
    "autoscaling/v1alpha2/Api": "0b3a081f9cfd79e73d18470eac08d81fbd976b3c0e2deb70ceb18f7ab453265c",
    "baremetal/v1/Api": "133ec472d603a6314a33a1b081251a81b1c56c17464c8173f1a8ba5b65bd3819",
    "baremetal/v3/PrivateNetworkApi": "cbba9f68f61f4ea25d001a5c443de19d2e7b9af5e0bde3bf7eb0e035300dde62",
    "billing/v2beta1/Api": "83eab01c1f9a1d0d36d3f410a8dbbe77a2da7dd315029021efa177f06b255130",
    "block/v1/Api": "5b4c4d4add737d27f88461f4132bbecc65d98c63f8eaf8b36fc9f541a912cdd2",
    "block/v1alpha1/Api": "af6f0259fd232cb64e81c89a20b622d1113f9e28fa218b1ae29b746444059795",
    "cockpit/v1/RegionalApi": "5dc5a2de46dce9e24b416b89bebf6a6eefce6fe9a7aeed9192a794993cabbf04",
    "containers/v1/Api": "a183171e34a057ed452d441585fa06d04bb89fafabb5498d66e5f4b729351c85",
    "containers/v1beta1/Api": "8b0796e67cb008c45c483e56d0c04a8aa1735b99c0ce7833622d9be24a70bc28",
    "data_orchestrator/v1alpha2/Api": "f8e060f7aacc8be0e1ca2ba79eee61fd181fe169fc1ddbc4c06c2ecbbd0391cd",
    "dataviz/v1alpha1/Api#experimental": "43da7077ad0a0ab60168dd5a45fe6c5897f389fdabe3ac1e3cb4361ed61a5f52",
    "datawarehouse/v1beta1/Api": "a33f64a3f0f45e7fbf571a333415310d166c3f1550328f165ebc4cc94e51dfea",
    "dedibox/v1/Api": "fa8402067ea4b6d3b7543011207355bbf6a8f7cc49fa01da9cf93f7e9d4767c0",
    "dedibox/v1/RpnV2Api#experimental": "dfa9be03906e3398c3d05e69ac40aacbc49b3d8f02932f59c8fce0e1dbe42d42",
    "domain/v2beta1/Api": "43d08979a03494508df5650458a6a3d44b1fda32ddf10f0174b0d0329da12d02",
    "domain/v2beta1/RegistrarApi": "d058966cc557cc2abd0d86b56067f201b20b5e6b0945fae49227d47ec6317ed7",
    "edge_services/v1beta1/Api": "6a8b31c640985a1fc23263546b446c33ec369a9d34a4c8d188b15aaff1be98bc",
    "environmental_footprint/v1alpha1/UserApi": "ebcb319b4fc3a1ab671e440751a1285a057207ecc7b4eedc05d6c814f5d53607",
    "file/v1alpha1/Api": "df0d64d56450572048cd248f122359ad700753f0996c3111d46231fb413e7c64",
    "flexible_ip/v1alpha1/Api": "055757bcc44938c8bc4dc25f3494b9283f0d6985ecbf1c92959650d5438f1a1c",
    "functions/v1beta1/Api": "ec88031b6db8788d135405edc31c9fbe2f5ed8b15b506d08fcb00d625c31c7ee",
    "iam/v1alpha1/Api": "42ff338cd8fc432b2ed9ea027460d78d37a25b8b70165132dea2ca6cbbd5f047",
    "inference/v1/Api": "730d6f41d1ad338668114de5253fd663713ad4ce08bdea1820a5c48b80bf9d2c",
    "instance/v1/Api": "9279930c922a3bf34618578c218c233a154026dd1497e7015a706b4bb070f180",
    "instance/v2alpha1/Api": "64849d2a2972a3d8680b21c03e0604d01e2954bf3920f8fb1215e494bcb72493",
    "instance/v2alpha1/Api#experimental": "a9da4075bfac7a637292955274eecd20d5b3c626e95ff63803f7a25ec95133ce",
    "instance/v2alpha1/VolumeApi": "70a26aae259c287e0dbdbc24532ea2ca1c76b17db66a5bbacd89141a6f8cc3dc",
    "interlink/v1beta1/Api": "da37991ebf8d2af7af9df2279391dd8d8c3140a7aaa7c248d2c519798e14ded8",
    "iot/v1/Api": "b2a8301d48faad43814f6a99bad79ca70abecfe3f1bd19b847c06cd6ac734ffc",
    "ipam/v1/Api": "38e436b59b31f6c32844ddef810464e48a7a2c54390b3d77fb234c4a3ee00da9",
    "k8s/v1/Api": "cfeb9f3aab53278b7ea8b82cd4e4e4170af272f2e6ccb63ce8e55a74ca5d391e",
    "kafka/v1alpha1/Api": "ffd46cdb6d6363e0739efd3359f1ef81b0cf813702b33b53267029e5b47efaa7",
    "key_manager/v1alpha1/Api": "c7f7039ed1c7f5576bfda3a16cecd5d1885fefe3a25f89800fe6236a59e83f3b",
    "lb/v1/ZonedApi": "0958afea344761d649e5a2ee971249bbbde154c8f0f9ebbb3b6ca5bcedd377b2",
    "lb/v1/ZonedApi#experimental": "ca866d783d559368648780963bb96dc7de540e6dce496a379384f0264b791772",
    "mailbox/v1alpha1/Api": "a24812d9cfe58933bc3e14f97e9a622fafbfa4c7f881819bbe18d7b1d06769c6",
    "messageq/v1alpha1/Api": "d63e3326cb3bd34209059b59baeae88348edf22435d2c7e2595e9b2ee6d0e668",
    "mongodb/v1/Api": "a8c2ad3a03b3ba12da59345510059c012eea2e69f9e29a09a74be3e94e1a2fd4",
    "mongodb/v1alpha1/Api": "4b592581f419b7de244cb223935b7bf23b73adc26360bd7f3ca4d151ec6ba181",
    "partner/v1/Api": "487eddee1dd7db17401c7932f628a2f3cdd706f2b3380d27462ece4cc34ed979",
    "product_catalog/v2alpha1/PublicCatalogApi": "9cca3be0ddc1933366e6af8b93a07b2a2510e20512ea30d2f0b91bfe0efd71db",
    "qaas/v1alpha1/Api": "f0485c2a45745ed770e84f0f4b0dfd64fff62dacc782aff81c071fc3f80942a3",
    "rdb/v1/Api": "f0227db4f31926847ab879db4afdc650f900020035dad23439e8c85b1fc743ac",
    "redis/v1/Api": "e5b579e833a28dd350102b35a7dcd4a5532cd5612c87e194ac03cf34e49f77d5",
    "s2s_vpn/v1alpha1/Api": "2393d47b3763f1d0a61c8c1af9c8231f5e57b1d05b4201d39d0a6ad5b68ad0c5",
    "searchdb/v1alpha1/Api": "56508b97af1937ef05f74b7483f0c1bf57cd0ba05c2fbb1d91c5122eef9388c4",
    "secret_manager/v1beta1/Api": "b6587966f5e0b8954eae2252e3762b221f790a71664a9e67d7745c1b17d001f8",
    "secret_manager/v1beta1/Api#experimental": "99a49d14de6a5d40c838269815064a325e2591786b39bfaacbef4bd4ff497087",
    "serverless_jobs/v1alpha1/Api": "09d50334122b107f116900973b4a39bb685bb1412468afda4dd1850d98c7f8f4",
    "serverless_jobs/v1alpha2/Api": "da8633aa39aefbdae2ead16c6932ad09bcf00e3856c81f65cb23d3c9c1c48067",
    "serverless_sqldb/v1alpha1/Api": "088091a3a0c07ca75c7d0771614eed09f2f0ffff1ed65b218addfab950cbc1ad",
    "transactional_email/v1alpha1/Api": "b9f3f24f5ee542f4f4d17d60ad29ff3ef272976fb988ff5bcd56484f119923b7",
    "vpc/v2/Api": "5e07cd09ccb5077b89f14775638fe3abeedcdf577f9a48ebaab682e6691975b5",
    "vpc/v2/Api#experimental": "6d3711e30da443ea7f507f7c252fb0e71fdf4a00b52724d8de53c1eac14b908c",
    "vpc_gw/v2/Api": "1b8f9ed10df8cbce636e12fb0739d19e8fa8203f3c61ee7eee63baae3fb21fef",
    "webhosting/v1/BackupApi": "c5d51bea88e3f0ef9c70fb12f29d950222dbd567f71e553be4583cdb195bed32",
    "webhosting/v1/HostingApi": "f8827aed69f5e657fb64d06342bce9e541c5cc51c9ebdb1359cd89472979d81c",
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
