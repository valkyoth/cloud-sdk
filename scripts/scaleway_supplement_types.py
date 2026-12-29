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
    "account/v3/ContractApi": "d876ec3103ea9ab9db19576406947f83524b1fb13470afcb8cc0fb49b09669d2",
    "apple_silicon/v1alpha1/Api": "f6e7515ba21cabf1dd5e4f6746f2f3cdfda374dd291633b4e401d1d1a71fdf8a",
    "apple_silicon/v1alpha1/PrivateNetworkApi": "7fda6ba066ad683789027d31469b51255a8d4e5b7017235aacc10886862491ae",
    "audit_trail/v1alpha1/Api": "1b2c7c8bd743ebf7dcf42550c769d4b0c22f9c0deeee8915e816a03f30432f9b",
    "autoscaling/v1alpha2/Api": "ed0a1393bb623f2672921545644996b834e9e41b01b3fc1107d201c918c6f521",
    "baremetal/v1/Api": "b71901e610c3da1d7542457fe27c649bd8994f0519d307a4aead8be240e12b1d",
    "baremetal/v3/PrivateNetworkApi": "dbe77691e5eb38e059acd11d65e862df5181cfdeae422350d1358c9d1b2af0e0",
    "billing/v2beta1/Api": "1be327fa30d3090404afdf834270d2244e21cc15d976dac2d6140918185a631c",
    "block/v1/Api": "bf99469bca73fb23588b8aa77e16bb925981ce25a28cae75763ac6e90cef6228",
    "block/v1alpha1/Api": "a42ffaf3ff73ba10acfed9ef3cac9b3983eece5f1247b2073366620ca79257d8",
    "cockpit/v1/RegionalApi": "d954b6d26c5709a13d6bade721882f28fb591c83dbc282cd7d7f21fd281c2622",
    "containers/v1/Api": "f67ff0fa2b82eb7eb627192a8265fa3833316415d7f7989a38b984661e61eaca",
    "containers/v1beta1/Api": "65eb1a942945c3c2eb7891205dd1e6d40d8bb122c90a046385ddeab423547f8d",
    "data_orchestrator/v1alpha2/Api": "65eb7d635a0b9dd10c640326337fd2a8a960da110d8976e13ef5a65ac014e338",
    "dataviz/v1alpha1/Api#experimental": "419c1f037f69176fabe1d86890bd0ab8b6039e75819b921bfd358a4a8c5e4ee2",
    "datawarehouse/v1beta1/Api": "9a5c77a7dfff2b6640eced9573c7431e634a41f8e13ea12ca517c5266efad3eb",
    "dedibox/v1/Api": "d65151eb8aac3928c4eec6e0d7a0d161138aa6d5ff373ac3ac106de2a85bf1ce",
    "dedibox/v1/RpnV2Api#experimental": "7b2d895762ff953658e1956eb84f7a117e1f009d6218dfc4112b4ba79250e10a",
    "domain/v2beta1/Api": "532657f8d25e3c057038189ca178fb63e54cad56522db3e49d761870756f4b9c",
    "domain/v2beta1/RegistrarApi": "373e178bf6410def7fa1d18a5b7f8923e60f3c08aba431fc95849adda36a9f39",
    "edge_services/v1beta1/Api": "e1e8aa20416493eab032950dd25a2ae2094433c9b9d3057e8988a96f1d6100de",
    "environmental_footprint/v1alpha1/UserApi": "049a276fb7724af340eb3ae7dcf3de35ab640d24496d7bcd5686299693dc83c9",
    "file/v1alpha1/Api": "22f3022a2078ff2640a411d7a7245068b7bc90d9d1b60a91071bc5a85358e376",
    "flexible_ip/v1alpha1/Api": "a61f2b6a3de12c910931fa78188664fbd4855c3978e57f1c3f9a168d8ca5c027",
    "functions/v1beta1/Api": "3fa44437925f37c25e7dc9b0797397402e3e13ffb91f8912284d9bd488e9aa0c",
    "iam/v1alpha1/Api": "a29e3d53541d9a1e7473e4497898003207190bc6a091f64cada79dcfc23aff87",
    "inference/v1/Api": "28fa29fee726d795d8901f6e7c9678b02e67c2a138a3124acb1b3c7998f454bc",
    "instance/v1/Api": "54374346bbf0d2a3a6fb41190c0213dda2d1ef5d3a34227686a888a5704fdb49",
    "instance/v2alpha1/Api": "f9c02edd4b88f1c6c61318689f4ccb5dcd16207d6e5b9ba57a85407850adfdc2",
    "instance/v2alpha1/Api#experimental": "a8953e087cb1426db5442b4ba13b48f8151a5f046d0337916e3da3cc331b1d40",
    "instance/v2alpha1/VolumeApi": "2a82fa22e916170727c6ce603e635f2f7f21c6db6d07ee7bcccce50a2efd57f3",
    "interlink/v1beta1/Api": "f3f531595d5ab21f492144484242e529399ae5ddafb0578f7dd21a3e57db85f7",
    "iot/v1/Api": "1b05f36121b80b0dbc2617c8b99d1ea03b99ae0746de623335f391e352f9ac33",
    "ipam/v1/Api": "dbd79f4653d0ad802fe54bc905850ddef2ba22471164f415d4e4d2d6f009b955",
    "k8s/v1/Api": "5b267e94afac391099cad014ca677fb3675559654aa73247b91c6a2258a6b49c",
    "kafka/v1alpha1/Api": "34a622343a88da083d37717ac8368100c1a3ff59f34dfbc6ae4ed59d9f5afa99",
    "key_manager/v1alpha1/Api": "a613c450e221e341bca752205e28380b712b27b715eff01d54f7fa6a8e9373f1",
    "lb/v1/ZonedApi": "5fc0ab12bfab3e154ca52ed5ceee01f3ce32b49713ba76f5210e7633d3b74b0b",
    "lb/v1/ZonedApi#experimental": "aed2970a514b0a3a9201ef0cdfef3eb3d492970b7fb4de48bbd10079fb326cc7",
    "mailbox/v1alpha1/Api": "a24812d9cfe58933bc3e14f97e9a622fafbfa4c7f881819bbe18d7b1d06769c6",
    "messageq/v1alpha1/Api": "5ebe1ca95f2912aab86610843e7b98027d15fc41f3e3d88db80d719f62c575e8",
    "mongodb/v1/Api": "3593db20ecc781c37250e838790cff6b4810ea0dd0662d6a564892ae501ded83",
    "mongodb/v1alpha1/Api": "c873e6eb7f0c3428875aac871b9b4f39a5fdaabc1191bf7a033d206e194fa673",
    "partner/v1/Api": "487eddee1dd7db17401c7932f628a2f3cdd706f2b3380d27462ece4cc34ed979",
    "product_catalog/v2alpha1/PublicCatalogApi": "9cca3be0ddc1933366e6af8b93a07b2a2510e20512ea30d2f0b91bfe0efd71db",
    "qaas/v1alpha1/Api": "c223e097b69f42b770375072274e054d275ab4488ef798bc6b00f3176ebce5ff",
    "rdb/v1/Api": "d29fbac7961eead36b79a749f6d719e3876cea33e5e72c2ecf5a3e7be22462cb",
    "redis/v1/Api": "21417b0cea0f5c0ddb7ee6cf8f81417b912bad42dd83ba4caadf8e78283a8061",
    "s2s_vpn/v1alpha1/Api": "08ae8775dc9638d4f16c2676e1bc0c7cb95497bca1dfbe73e1f4e6249a1ef588",
    "searchdb/v1alpha1/Api": "001b0526125b3318043ce132d1318c72f7075e0ea08a17d3289f8e2b22550540",
    "secret_manager/v1beta1/Api": "0864fd34c788401a8d88e7db3ba9f3187513974cff88ecfcdc914f19e8e974d8",
    "secret_manager/v1beta1/Api#experimental": "2d0ad38eeff4c128e6d9da89c251d52f12a67338545116b141fb21a1923fe230",
    "serverless_jobs/v1alpha1/Api": "2a03ac0d02c952dc8556633fd99c6b81e832c0e5b334377bc4f7fb7913f41f65",
    "serverless_jobs/v1alpha2/Api": "fd84bc0317ae043cc81df2f4128f616705123122a3cf3b7d382d8a122ebbef83",
    "serverless_sqldb/v1alpha1/Api": "088091a3a0c07ca75c7d0771614eed09f2f0ffff1ed65b218addfab950cbc1ad",
    "transactional_email/v1alpha1/Api": "c38c2a147de5e396ef806f64e9d29ff004a6cf458d7304f37922327a540d8826",
    "vpc/v2/Api": "8589278f34d791c711182cb988a924fa36b7c0b6573b47074af1f267f9368341",
    "vpc/v2/Api#experimental": "87ad144a6a7a7034704045e4df872ed96ad62273f16023535796b3e542ca2885",
    "vpc_gw/v2/Api": "c8222015588ef40bf79bf0df7ed50ab07071f352b1589bfc82a02e62f321662c",
    "webhosting/v1/BackupApi": "c5d51bea88e3f0ef9c70fb12f29d950222dbd567f71e553be4583cdb195bed32",
    "webhosting/v1/HostingApi": "068c39fa5885d1e555a3f5fcd74524bbeeeb4848799205faaccbc20daedea850",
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
