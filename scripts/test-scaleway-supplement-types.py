#!/usr/bin/env python3
"""Offline coverage, immutability and drift checks for the control type projection."""

import ast
from collections import Counter
from copy import deepcopy
from functools import lru_cache
import re
import unittest
from unittest.mock import patch

import check_scaleway_coverage as coverage
from scaleway_clients import read_source
from scaleway_control_wire import CSV, EXTRA_QUERY, body_groups, file_modes, query_plan
from scaleway_field_graph import fingerprint
from scaleway_inventory import load_json
from scaleway_ownership import operation_key
from scaleway_source_fetch import InventoryError
from scaleway_sdk_ast import annotation, parse, simple
from scaleway_sdk_wire import expected, structure
import scaleway_sdk_surface as go
import scaleway_supplement_types as su


def setUpModule():
    global pairs, before, models, rows, result
    for target in ("check_scaleway_inventory.fetch", "scaleway_clients.fetch", "socket.create_connection"):
        guard = patch(target, side_effect=AssertionError("network not allowed"))
        guard.start()
        unittest.addModuleCleanup(guard.stop)
    coverage.build_parser()
    pairs = list(coverage.schemas(load_json(coverage.LOCK.read_bytes())))
    before = fingerprint(pairs_as_lists())
    guard = patch.object(coverage, "schemas", return_value=pairs)
    guard.start()
    unittest.addModuleCleanup(guard.stop)
    result = su.inventory()
    rows, models = {}, {}
    for entry, raw in pairs:
        schema = su.enriched(entry, raw)
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            assert schema is raw
            continue
        models[su._label(entry)] = schema
        for row in entry["operations"]:
            rows[operation_key(entry, row)] = entry, raw, row


def pairs_as_lists():
    return [[entry, schema] for entry, schema in pairs]


def body(key: str, *, raw=False):
    entry, original, row = rows[key]
    schema = original if raw else models[su._label(entry)]
    op = schema["paths"][row["path"]][row["method"].lower()]
    return op["requestBody"]["content"]["application/json"]["schema"]["properties"]


def component(label: str, name: str):
    return models[label]["components"]["schemas"][name]


class Types(unittest.TestCase):
    def test_account_folder_is_an_empty_response_marker_only(self):
        key = "audit_trail/v1alpha1/Api/ListEvents"
        entry, schema, _ = rows[key]
        marker = "scaleway.audit_trail.v1alpha1.AccountFolderInfo"
        types = su.Types(entry, schema)
        types.empty(marker, False)
        with patch("scaleway_supplement_sdk.read_source", return_value="export interface AccountFolderInfo { id: string }"):
            with self.assertRaises(InventoryError):
                types.empty(marker, False)
        changed = deepcopy(schema)
        changed["components"]["schemas"][marker]["properties"] = {"id": {"type": "string"}}
        with self.assertRaises(InventoryError):
            su.Types(entry, changed).empty(marker, False)

    def test_pinned_python_field_types(self):
        @lru_cache(maxsize=1)
        def declarations(file):
            _, family, version, _ = file.split("/")
            tree = parse(read_source(f"scaleway-async/scaleway_async/{family}/{version}/types.py"))
            return {simple(cls.name): {simple(n.target.id): annotation(n.annotation) for n in cls.body
                                        if isinstance(n, ast.AnnAssign)}
                    for cls in tree.body if isinstance(cls, ast.ClassDef)}

        missing, matches = set(), 0
        for entry, raw in pairs:
            if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
                continue
            types = None
            for f in su._fields(entry, raw):
                if f.change in {"empty", "point"}:
                    continue
                types = types or su.Types(entry, raw)
                if f.change == "scalar":
                    proof = types.wrapper(f.parent, su.WRAPPERS[f.parent][0], raw)
                else:
                    proof = types.field(f.parent, f.name, f.request)
                if proof.basis in {"file-bridge", "metadata-bridge"}:
                    continue
                classes = declarations(proof.file)
                target = expected(proof.kind).replace("scw.JSONObject", "dict[str, Any]")
                target = target.replace("list[byte]", "str").replace("float64", "float")
                for reference in proof.field.split(", "):
                    cls, member = map(simple, reference.split("."))
                    if cls not in classes:
                        missing.add((entry["family"], cls, member))
                        continue
                    value = classes[cls][member]
                    base = value[9:-1] if value.startswith("Optional[") else value
                    self.assertEqual(simple(target), simple(base), reference)
                    matches += 1
        self.assertEqual(matches, 261)
        self.assertEqual(missing, {("instance", "setsnapshotrequest", "tags"),
                                   ("instance", "setsecuritygrouprequest", "tags")})

    def test_denominator_and_reachable_inventory(self):
        self.assertEqual(len(models), 98)
        self.assertEqual(len(rows), 1591)
        self.assertEqual(result.keys(), rows.keys())
        self.assertEqual(sum(bool(x["changes"]) for x in result.values()), 308)
        self.assertEqual(sum(len(x["empty"]) for x in result.values()), 444)
        self.assertEqual(Counter(v for x in result.values() for v in x["changes"].values()),
                         {"base64": 51, "items": 146, "map": 243, "open-map": 22, "point": 5, "scalar": 25})
        self.assertEqual(sum("open-map" in x["changes"].values() for x in result.values()), 16)
        self.assertEqual(fingerprint(result), "f815c98d6689a0a3c60a7ec3647763b05ad63ed5ee4ced0daad89867492944e9")

    def test_physical_declarations_and_originals(self):
        declarations = Counter()
        unchanged = 0
        for entry, raw in pairs:
            if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
                self.assertIs(su.enriched(entry, raw), raw)
                continue
            model = models[su._label(entry)]
            unchanged += model is raw
            for field in su._fields(entry, raw):
                node = model
                for part in field.path:
                    node = node[part]
                if field.change == "empty":
                    self.assertEqual(node, field.node)
                    declarations["empty"] += 1
                else:
                    evidence = node[su.ANNOTATION]
                    self.assertEqual(evidence["original"], field.node)
                    self.assertTrue(evidence["source"].startswith("https://"))
                    self.assertTrue(evidence["declaration"])
                    declarations[evidence["change"]] += 1
        self.assertEqual(unchanged, 48)
        self.assertEqual(declarations, {"items": 122, "empty": 179, "map": 88, "open-map": 10,
                                        "point": 4, "base64": 45, "scalar": 5})
        self.assertEqual(before, fingerprint(pairs_as_lists()))

    def test_list_items_and_nullable_form(self):
        for key, name in (
            ("instance/v1/Api/SetVolume", "tags"), ("instance/v1/Api/UpdateServer", "private_nics"),
            ("k8s/v1/Api/UpdateCluster", "feature_gates"), ("containers/v1/Api/UpdateContainer", "args"),
            ("interlink/v1beta1/Api/UpdateRoutingPolicy", "prefix_filter_in"),
        ):
            node = body(key)[name]
            self.assertEqual(node["type"], ["array", "null"])
            self.assertEqual(node["items"], {"type": "string"})
            self.assertNotIn("items", body(key, raw=True)[name])
        self.assertEqual(body("instance/v1/Api/SetVolume")["tags"][su.ANNOTATION]["basis"], "volume-sibling")
        self.assertEqual(component("instance/v1/Api", "scaleway.std.StringsValue")["items"], {"type": "string"})

    def test_maps_do_not_create_literal_fields(self):
        key = "instance/v1/Api/CreateServer"
        volumes = body(key)["volumes"]
        self.assertNotIn("properties", volumes)
        self.assertTrue(volumes["additionalProperties"]["$ref"].endswith(".VolumeServerTemplate"))
        self.assertIn("<volumeKey>", body(key, raw=True)["volumes"]["properties"])
        node = body("functions/v1beta1/Api/UpdateFunction")["environment_variables"]
        self.assertEqual(node["type"], ["object", "null"])
        self.assertEqual(node["additionalProperties"], {"type": "string"})
        ipam = body("baremetal/v3/PrivateNetworkApi/SetServerPrivateNetworks")["per_private_network_ipam_ip_ids"]
        self.assertEqual(ipam["additionalProperties"]["type"], ["array", "null"])
        self.assertEqual(ipam["additionalProperties"]["items"], {"type": "string"})
        tags = component("instance/v2alpha1/Api", "scaleway.instance.v2alpha1.ResourceCounts")
        self.assertEqual(tags["properties"]["servers_by_type"]["additionalProperties"]["format"], "uint32")

    def test_dynamic_values_are_narrow(self):
        for key, name in (("containers/v1beta1/Api/CreateCron", "args"),
                          ("functions/v1beta1/Api/UpdateCron", "args"),
                          ("iot/v1/Api/PutTwinDocument", "data")):
            node = body(key)[name]
            self.assertNotIn("x-open-json", node)
            self.assertEqual(node["additionalProperties"], {"type": "object", "x-open-json": True})
            self.assertEqual(node[su.ANNOTATION]["go-type"], "*scw.JSONObject")
        event = component("audit_trail/v1alpha1/Api", "scaleway.audit_trail.v1alpha1.Event")
        self.assertTrue(event["properties"]["request_body"]["additionalProperties"]["x-open-json"])
        self.assertNotIn("x-open-json", component("lb/v1/ZonedApi", "scaleway.lb.v1.HealthCheck.TcpConfig"))
        self.assertEqual(body("containers/v1/Api/UpdateContainer")["args"]["items"], {"type": "string"})

    def test_bytes_wrappers_and_tuple(self):
        data = body("k8s/v1/Api/CreatePool")["user_data"]["additionalProperties"]
        self.assertEqual(data["contentEncoding"], "base64")
        for key, member in (("instance/v2alpha1/Api/SetUserData", "content"),
                            ("secret_manager/v1beta1/Api/CreateSecretVersion", "data")):
            self.assertEqual(body(key)[member]["contentEncoding"], "base64")
        for label, model, base in (("key_manager/v1alpha1/Api", "Bytes", "string"),
                                   ("baremetal/v1/Api", "Bytes", "string"),
                                   ("k8s/v1/Api", "Float", "number"), ("rdb/v1/Api", "Float", "number"),
                                   ("billing/v2beta1/Api", "Double", "number")):
            node = component(label, "google.protobuf." + model + "Value")
            self.assertEqual(node["type"], [base, "null"])
            self.assertIn("value", node[su.ANNOTATION]["original"]["properties"])
            if base == "string":
                self.assertEqual(node["contentEncoding"], "base64")
            else:
                self.assertEqual(node["format"], model.lower())
        point = component("iot/v1/Api", "scaleway.std.TimeSeries.Point")
        self.assertTrue(point["x-time-series-point"])
        self.assertEqual(point["items"]["oneOf"], [{"type": "string", "format": "date-time"}, {"type": "number"}])

    def test_edited_projection_cannot_touch_source(self):
        entry, original, row = rows["functions/v1beta1/Api/CreateCron"]
        model = su.enriched(entry, original)
        model["paths"][row["path"]]["post"]["operationId"] = "Changed"
        self.assertEqual(original["paths"][row["path"]]["post"]["operationId"], "CreateCron")

    def test_untyped_and_forged_nodes_fail_closed(self):
        entry, raw, _ = rows["functions/v1beta1/Api/CreateCron"]
        for invalid in (
            {}, {"type": "array", "items": {}}, {"type": "object", "additionalProperties": True},
            {"type": "object", "properties": {"<key>": {}, "other": {"type": "string"}}},
            {"type": "object", "x-open-json": True}, {"type": "object", su.ANNOTATION: {}},
            {"type": "object", "properties": {"<fieldKey>": {"type": "object"}}},
        ):
            schema = deepcopy(raw)
            schema["components"]["schemas"]["scaleway.functions.v1beta1.Cron"]["properties"]["args2"] = invalid
            with self.subTest(invalid), self.assertRaises(InventoryError):
                su.enriched(entry, schema)

    def test_changes_need_review(self):
        entry, raw, _ = rows["functions/v1beta1/Api/CreateCron"]
        for change in ({"description": "changed"}, {"properties": {"<fieldKey>": {"type": "string"}}}):
            schema = deepcopy(raw)
            schema["components"]["schemas"]["scaleway.functions.v1beta1.Cron"]["properties"]["args"].update(change)
            with self.assertRaises(InventoryError):
                su.enriched(entry, schema)
        with self.assertRaisesRegex(InventoryError, "review"):
            su.enriched(entry | {"schema_url": "https://example.invalid"}, raw)
        entry, schema, _ = deepcopy(rows["k8s/v1/Api/UpdateCluster"])
        schema["components"]["schemas"]["google.protobuf.FloatValue"]["properties"]["extra"] = {}
        with self.assertRaisesRegex(InventoryError, "wrapper"):
            su.enriched(entry, schema)


class Wire(unittest.TestCase):
    def test_declared_choice_members_match_sdk_except_reviewed_omissions(self):
        extra, unmatched, matched = set(), set(), 0
        for label, model in models.items():
            roots = [(False, name, obj) for name, obj in model["components"].get("schemas", {}).items()]
            for item in model["paths"].values():
                for op in item.values():
                    if isinstance(op, dict) and "requestBody" in op:
                        roots.extend((True, op["operationId"], part["schema"])
                                     for part in op["requestBody"]["content"].values())
            types = None
            for request, name, node in roots:
                if "properties" not in node:
                    continue
                groups = body_groups(node)
                expected_groups = groups["exclusive"] + groups["mandatory"]
                if not expected_groups:
                    continue
                entry = next(e for e, _ in pairs if su._label(e) == label)
                types = types or su.Types(entry, model)
                package = types.package
                go_name = package.request(types.rows[name]) if request else name
                local = re.sub(r"^scaleway\.[^.]+\.v[a-z0-9]+\.", "", go_name)
                key = local.removeprefix("Input.").replace(".", "").lower()
                if key not in package.structs:
                    unmatched.add((label, local))
                    continue
                decl = structure(re.sub(r"^\t//$", "", package.structs[key][1], flags=re.M))
                sdk_groups = [{decl.fields[member].tag for member in group} for group in decl.groups]
                self.assertEqual(len(expected_groups), len(sdk_groups))
                if (label, local) == ("audit_trail/v1alpha1/Api", "Resource"):
                    self.assertEqual(len(sdk_groups), 1)
                    self.assertEqual(set(expected_groups[0]) - sdk_groups[0], {"account_folder_info"})
                    sdk_groups[0].add("account_folder_info")  # Verified against the JS SDK.
                for names in expected_groups:
                    actual, = [g for g in sdk_groups if set(names) <= g]
                    extra.update((label, local, field) for field in actual - set(names))
                    matched += 1
        self.assertEqual(matched, 249)
        self.assertEqual(unmatched, {("iam/v1alpha1/Api", "CheckPermissionsRequest.Permission")})
        self.assertEqual(extra, {("lb/v1/ZonedApi", "PrivateNetwork", "ipam_config")} | {
            (label, model, "sqs_config") for label in ("functions/v1beta1/Api", "containers/v1beta1/Api")
            for model in ("CreateTriggerRequest", "Trigger")
        })

    def test_choice_groups_include_single_required_arm(self):
        counts = Counter()
        for model in models.values():
            roots = list(model["components"].get("schemas", {}).values())
            for item in model["paths"].values():
                for op in item.values():
                    if isinstance(op, dict) and "requestBody" in op:
                        roots.extend(p["schema"] for p in op["requestBody"]["content"].values())
            for node in roots:
                if "properties" in node:
                    counts.update(k for k, groups in body_groups(node).items() for _ in groups)
        self.assertEqual(counts, {"exclusive": 203, "mandatory": 47})
        key = "serverless_jobs/v1alpha2/Api/CreateTrigger"
        entry, raw, row = rows[key]
        node = raw["paths"][row["path"]]["post"]["requestBody"]["content"]["application/json"]["schema"]
        self.assertEqual(body_groups(node)["mandatory"], [["cron_config"]])
        with self.assertRaises(InventoryError):
            body_groups(node | {"oneOf": []})
        with self.assertRaises(InventoryError):
            body_groups(node | {"oneOf": [{"required": ["missing"]}]})

    def test_query_constraints_and_cardinality(self):
        counts = Counter(k for v in result.values() for k, items in v["query"].items() for _ in items)
        self.assertEqual(counts, {"repeated": 163, "csv": 9, "mandatory": 7, "exclusive": 14, "excluded_sdk": 2})
        delete = result["instance/v2alpha1/Api/DeleteServer"]["query"]
        self.assertEqual(delete["repeated"], ["delete_ip_ids", "delete_volume_ids", "delete_private_nic_ids"])
        self.assertIn(["delete_all_volumes", "delete_volume_ids"], delete["exclusive"])
        self.assertEqual(delete["mandatory"], [])
        self.assertEqual(result["autoscaling/v1alpha2/Api/ListAlerts"]["query"]["mandatory"],
                         [["group_id", "project_id"]])
        for key, names in CSV.items():
            self.assertEqual(result[key]["query"]["csv"], list(names))
        for key, names in EXTRA_QUERY.items():
            self.assertEqual(result[key]["query"]["excluded_sdk"], list(names))

    def test_unknown_query_dialect_and_changed_constraint_fail(self):
        key = "instance/v2alpha1/Api/DeleteServer"
        for change in ({"style": "matrix"}, {"explode": False}, {"description": "changed"}):
            entry, schema, row = deepcopy(rows[key])
            params = schema["paths"][row["path"]]["delete"]["parameters"]
            next(p for p in params if p["name"] == "delete_ip_ids").update(change)
            with self.assertRaises(InventoryError):
                query_plan(entry, schema, row)

    def test_file_wire_modes(self):
        files = Counter(mode for r in result.values() for mode in r["files"].values())
        self.assertEqual(files, {"raw": 1, "raw-text/plain": 1, "json-file": 20})
        self.assertEqual(result["k8s/v1/Api/GetUserData"]["files"], {"200": "json-file"})
        self.assertEqual(result["instance/v1/Api/GetServerUserData"]["files"], {"200": "raw"})
        self.assertEqual(result["instance/v1/Api/SetServerUserData"]["files"], {"request": "raw-text/plain"})
        entry, schema, row = deepcopy(rows["instance/v1/Api/SetServerUserData"])
        schema["paths"][row["path"]]["patch"]["requestBody"]["content"] = {}
        with self.assertRaises(InventoryError):
            file_modes(entry, schema, row)

    def test_exact_go_query_wire_sets(self):
        files, _ = go.sources(load_json(coverage.LOCK.read_bytes()), go.DIRECTORY, go.SDK)
        routes = {go.key(r): (path, body) for path, text in files.items() for r, body in go.requests(text)}
        missing = set()
        for key, (_, schema, row) in rows.items():
            item = schema["paths"][row["path"]]
            op = item[row["method"].lower()]
            params = [*item.get("parameters", []), *op.get("parameters", [])]
            names = {p["name"] for p in params if p["in"] == "query"}
            if go.key(row) not in routes:
                if names:
                    missing.add(key)
                continue
            path, body_text = routes[go.key(row)]
            csv = re.findall(r'parameter.AddToQuery\(query, "(\w+)", strings.Join\(req\.\w+, ","\)\)', body_text)
            normal = dict(re.findall(r'parameter.AddToQuery\(query, "(\w+)", req\.(\w+)\)', body_text))
            self.assertEqual(len(csv) + len(normal), body_text.count("parameter.AddToQuery("), key)
            self.assertEqual(set(normal) | set(csv), names | set(EXTRA_QUERY.get(key, ())), key)
            self.assertEqual(set(csv), set(CSV.get(key, ())), key)
            repeated = result[key]["query"]["repeated"]
            if repeated:
                request = re.search(r"\(req \*(\w+)", body_text)[1]
                decl = re.search(r"^type " + request + r" struct \{\n(.*?)^}", files[path], re.M | re.S)[1]
                for name in repeated:
                    self.assertRegex(decl, r"\t" + normal[name] + r"\s+\*?\[\]\w+\s", key)
        self.assertEqual(missing, {"generative_apis/v1/Api/ListConsumptionLimits",
                                   "marketplace/v2/ConsoleApi/ListFullImages", "mnq/v1beta1/ConsoleApi/GetProtocols"})

    def test_pinned_cross_client_file_and_csv_evidence(self):
        paths = {("instance", "v1"), ("dedibox", "v1")}
        for key, record in result.items():
            if "json-file" in record["files"].values():
                family, version = key.split("/")[:2]
                paths.add(("container" if family == "containers" else family, version))
        downloads, joined = 0, 0
        for family, version in sorted(paths):
            py = read_source(f"scaleway-async/scaleway_async/{family}/{version}/api.py")
            ts = read_source(f"packages_generated/{family}/src/{version}/api.gen.ts")
            count = py.count("return unmarshal_ScwFile(res.json())")
            self.assertEqual(count, ts.count("this.client.fetch<Blob>"))
            self.assertEqual(count, ts.count("responseType: 'blob'"))
            self.assertEqual(count, ts.count("['dl', 1]"))
            self.assertEqual(py.count('",".join('), ts.count(".join(',')"))
            joined += py.count('",".join(')
            downloads += count
        self.assertEqual((downloads, joined), (20, 9))


if __name__ == "__main__":
    unittest.main()
