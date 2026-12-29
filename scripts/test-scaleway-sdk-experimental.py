#!/usr/bin/env python3
"""Offline review, source integrity, AST, wire and C3 regressions for experimental SDK coverage."""

import argparse
import ast
from collections import Counter
from copy import deepcopy
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import check_scaleway_coverage as coverage
from scaleway_field_graph import operation_graph
import scaleway_sdk_ast as py
import scaleway_sdk_experimental as ex
from scaleway_sdk_review import Review, decisions
import scaleway_sdk_surface as go
from scaleway_sdk_wire import Models, bindings, check_type, localities, structure
from scaleway_source_fetch import InventoryError

CONTROL = ex.DIRECTORY


def setUpModule():
    global control, pairs, index, models, actions, go_files
    for target in ("check_scaleway_inventory.fetch", "scaleway_clients.fetch"):
        guard = patch(target, side_effect=AssertionError("network not allowed"))
        guard.start()
        unittest.addModuleCleanup(guard.stop)
    control = go.load_json(go.read(CONTROL / "inventory.json"))
    pairs = ex.experimental_schemas(control, CONTROL)
    index = go.load_json(go.read(ex.EVIDENCE / "index.json"))
    go_files, _ = go.sources(control, CONTROL, go.SDK)
    actions, models = {}, {}
    for entry, schema in pairs:
        for row in entry["operations"]:
            name = row["operation_id"]
            actions[name] = schema["paths"][row["path"]][row["method"].lower()]
            models[name] = schema["components"]["schemas"]


def body(action):
    return actions[action]["requestBody"]["content"]["application/json"]["schema"]


def params(action):
    return {p["name"]: p for p in actions[action]["parameters"]}


def choices(schema):
    return [v["required"][0] for v in schema["allOf"][0]["oneOf"]]


class Evidence(unittest.TestCase):
    def test_exact_unmatched_denominator(self):
        prior = go.load_json(go.read(go.SDK / "routes.json"))
        baseline = {go.key(r) for f in prior["files"].values() for r in f["routes"] if r["scope"] == "unresolved"}
        rows = index["routes"]
        self.assertEqual(len(baseline), 137)
        self.assertEqual({go.key(r) for r in rows.values()}, baseline)
        self.assertEqual(Counter(r["status"] for r in rows.values()), {"experimental": 122, "excluded": 15})
        self.assertEqual({go.key(o) for entry, _ in pairs for o in entry["operations"]},
                         {go.key(r) for r in rows.values() if r["owner"]})
        table = go.read(ex.EVIDENCE / "review.md").decode()
        for key, r in rows.items():
            self.assertIn(key, table)
            self.assertIn(r["go"], table)
            self.assertIn(r["python"], table)
            self.assertTrue(index["reviews"][r["review"]]["constraint"])
        self.assertEqual({k.split("/")[-1] for k, r in rows.items() if not r["owner"]}, {
            "SearchAvailableDomainsConsole", "GetServiceInfo", "CreateJWT", "StartUserWebAuthnRegistration",
            "FinishUserWebAuthnRegistration", "ListUserWebAuthnAuthenticators", "UpdateWebAuthnAuthenticator",
            "DeleteWebAuthnAuthenticator", "setServer", "ListJobResources", "GetJobLimits",
            "ListJobsResources", "GetJobsLimits", "AuthExternalNode", "GetNodeMetadata",
        })

    def test_c3_and_pagination(self):
        with patch.object(coverage, "schemas", return_value=pairs):
            contracts = coverage.summarize(coverage.control_contracts(control))
        self.assertEqual(set(contracts), {k for k, r in index["routes"].items() if r["owner"]})
        self.assertEqual(sum(r["fields"] for r in contracts.values()), 5988)
        self.assertEqual(Counter(c["owner"] for c in contracts.values()), {
            16: 1, 17: 16, 19: 2, 20: 2, 31: 1, 34: 12, 36: 1, 39: 34, 40: 31, 64: 19, 68: 3,
        })
        self.assertEqual(Counter(c["locality"] for c in contracts.values()), {"global": 94, "region": 23, "zone": 5})
        self.assertEqual(Counter(c["progress"].get("style") for c in contracts.values()),
                         {None: 89, "PageSize": 32, "PageToken": 1})
        self.assertEqual([k for k, v in contracts.items() if v["deprecated"]], ["autoscaling/v1alpha2/Api/ListLogs"])
        for key, contract in contracts.items():
            self.assertEqual(contract["stability"], "experimental")
            self.assertEqual(contract["owner"], index["routes"][key]["owner"])
            self.assertEqual(contract["responses"], ["2XX"])
            self.assertEqual((contract["authority"], contract["auth"]), ("api.scaleway.com", "X-Auth-Token"))

    def test_complete_reachable_graph(self):
        self.assertEqual(len(pairs), 18)
        for entry, schema in pairs:
            self.assertTrue(entry["experimental"])
            self.assertEqual(go.parse_schema(go.canonical_bytes(schema)), schema)
            declarations = set()
            for row in entry["operations"]:
                graph = operation_graph(schema, row["path"], row["method"])
                declarations.update(k for k in graph if k.startswith("#/components/schemas/") and k.count("/") == 3)
                attributes = graph["operation"]["attributes"]
                self.assertEqual(attributes["x-sdk-stage"], "experimental")
                self.assertEqual(attributes["x-direct-http-support"], "not-established")
                self.assertTrue(attributes["x-preconditions"])
            self.assertEqual(declarations, {"#/components/schemas/" + name for name in schema["components"]["schemas"]})

    def test_changed_inventory_rejected(self):
        changed = deepcopy(control)
        changed["entries"][0]["disposition"] = "supported"
        with self.assertRaisesRegex(InventoryError, "raw December"):
            ex.derive(changed, CONTROL, go.SDK)

    def test_unknown_method_or_changed_verb_rejected(self):
        row = dict(method="PATCH", receiver="API", operation_id="CreateBudget")
        file = "api/billing/v2/billing_sdk.go"
        for name in ("CreateBudget", "NewOperation"):
            with self.assertRaisesRegex(InventoryError, "unknown or changed"):
                ex.project_file(file, go_files[file], [row | {"operation_id": name}], decisions(), {})

    def test_regeneration_and_tamper_checks(self):
        with tempfile.TemporaryDirectory() as work:
            target = Path(work) / "candidate"
            self.assertEqual(ex.regenerate(control, CONTROL, go.SDK, target), pairs)
            self.assertEqual(len(list(target.iterdir())), 20)
            for path in target.iterdir():
                self.assertEqual(path.read_bytes(), (ex.EVIDENCE / path.name).read_bytes())
            with self.assertRaises(InventoryError):
                ex.regenerate(control, CONTROL, go.SDK, target)
            with patch.object(ex, "derive", return_value=(pairs, index)):
                extra = target / "extra"
                extra.touch()
                with self.assertRaisesRegex(InventoryError, "membership"):
                    ex.experimental_schemas(control, CONTROL, evidence=target)
                extra.unlink()
                for name in ("index.json", "review.md", "billing.v2.Api.openapi.json"):
                    file = target / name
                    original = file.read_bytes()
                    file.write_bytes(original + b" ")
                    with self.assertRaisesRegex(InventoryError, "evidence changed"):
                        ex.experimental_schemas(control, CONTROL, evidence=target)
                    file.unlink()
                    file.symlink_to(ex.EVIDENCE / name)
                    with self.assertRaises(ValueError):
                        ex.experimental_schemas(control, CONTROL, evidence=target)
                    file.unlink()
                    file.write_bytes(original)


class Contracts(unittest.TestCase):
    def test_request_placement(self):
        self.assertEqual(len(actions), 122)
        self.assertEqual(sum(len(op["parameters"]) for op in actions.values()), 249)
        self.assertEqual(sum("requestBody" in op for op in actions.values()), 50)
        self.assertEqual(sum("content" in op["responses"]["2XX"] for op in actions.values()), 98)
        for action in ("DisableRpnV2GroupCompatibility", "TransferToIpam", "StartSpotServer",
                       "EnableCustomRoutesPropagation"):
            self.assertEqual(body(action), {"type": "object", "additionalProperties": False})
        for action in ("DeleteRpnGroupMembers", "DeleteRpnV2Members", "RemoveIP"):
            self.assertEqual(set(body(action)["required"]), {"ip_ids" if action == "RemoveIP" else "member_ids"})
            self.assertEqual({p["in"] for p in params(action).values()}, {"path"})
        self.assertEqual(params("TransferToIpam")["ip_id"]["schema"]["x-go-field"], "IPID")

    def test_billing_precision_and_file_encoding(self):
        money = models["GetBudget"]["scw.Money"]["properties"]
        self.assertEqual(money["units"]["format"], "int64")
        self.assertEqual(money["units"]["x-python-type"], "float")
        self.assertEqual((money["nanos"]["minimum"], money["nanos"]["maximum"]), (-999999999, 999999999))
        self.assertEqual(body("CreateBudget")["required"], ["organization_id", "consumption_limit", "enabled"])
        self.assertFalse(body("CreateBudget")["properties"]["organization_id"]["x-python-required"])
        self.assertEqual(choices(body("CreateBudgetAlertNotification")),
                         ["sms_phone_numbers", "email_addresses", "webhook_urls"])
        for action in ("DownloadRefund", "DownloadInvoice", "DownloadDeploymentCertificateAuthority"):
            model = actions[action]["responses"]["2XX"]["content"]["application/json"]["schema"]
            self.assertEqual(model, go.ref("scw.File"))
            self.assertEqual(models[action]["scw.File"]["properties"]["content"]["contentEncoding"], "base64")
        self.assertEqual(body("ParseSamlMetadata")["properties"]["file"]["$ref"], "#/components/schemas/Input.scw.File")

    def test_dataviz_inputs_and_filters(self):
        self.assertEqual(params("CreateDeployment")["region"]["schema"]["enum"], ["fr-par"])
        self.assertTrue(body("CreateDeployment")["properties"]["password"]["x-sensitive"])
        self.assertEqual(body("CreateDeployment")["properties"]["endpoints"]["items"], go.ref("Input.EndpointSpec"))
        self.assertEqual(choices(models["CreateDeployment"]["Input.EndpointSpec"]), ["public", "private_network"])
        self.assertEqual(choices(body("UpgradeDeployment")), ["node_count", "volume_size_bytes"])
        self.assertFalse(body("UpdateDeployment").get("required"))
        tags = params("ListDeployments")["tags"]
        self.assertEqual((tags["style"], tags["explode"], tags["required"]), ("form", True, False))
        self.assertEqual(tags["schema"]["items"], {"type": "string"})

    def test_dedibox_ids_maps_and_vlan(self):
        invoice = params("DownloadInvoice")["invoice_id"]
        self.assertEqual((invoice["in"], invoice["schema"]["type"]), ("path", "integer"))
        self.assertNotIn("minLength", invoice["schema"])
        vlan = body("UpdateRpnV2VlanForMembers")["properties"]["vlan"]
        self.assertEqual((vlan["minimum"], vlan["maximum"]), (0, 3967))
        offer = models["ListRpnSans"]
        self.assertEqual(len(choices(offer["Offer"])), 12)
        server = offer["OfferServerInfo"]["properties"]
        self.assertEqual(server["stock_by_datacenter"]["additionalProperties"]["enum"], ["empty", "low", "available"])
        self.assertEqual(server["availability_by_datacenter"]["additionalProperties"],
                         go.ref("OfferServerInfoAvailability"))

    def test_spot_migrations_and_confirmations(self):
        for name in ("PlanBlockMigration", "ApplyBlockMigration"):
            self.assertEqual(choices(body(name)), ["volume_id", "snapshot_id"])
        self.assertEqual(body("ApplyBlockMigration")["required"], ["validation_key"])
        key = body("ApplyBlockMigration")["properties"]["validation_key"]
        self.assertTrue(key["x-sensitive"] and key["x-python-required"])
        self.assertEqual(key["x-go-json"], "validation_key,omitempty")
        for model in ("Volume", "Snapshot"):
            self.assertEqual(models["PlanBlockMigration"][model]["properties"]["srn"]["x-evidence"], "go-only")
        self.assertIn("it-mil-3", params("StartSpotServer")["zone"]["schema"]["enum"])
        self.assertNotIn("it-mil-3", params("ApplyBlockMigration")["zone"]["schema"]["enum"])

    def test_edge_vps_secrets_and_legacy_routes(self):
        self.assertEqual(choices(body("CheckPEMChain")), ["secret", "raw"])
        self.assertEqual(actions["ListServers"]["x-exactly-one-query"], ["organization_id", "project_id"])
        self.assertTrue(body("ChangeServerPassword")["properties"]["password"]["x-sensitive"])
        self.assertNotIn("organization_id", params("BrowseSecrets"))
        self.assertIn("type", params("BrowseSecrets"))
        self.assertEqual(choices(models["BrowseSecrets"]["BrowseSecretsResponseItem"]), ["secret", "folder"])
        self.assertIn("Cannot be undone", actions["EnableCustomRoutesPropagation"]["x-preconditions"])
        self.assertIn("irreversible", actions["TransferToIpam"]["x-preconditions"])
        self.assertIn("page_token", params("ListLogs"))
        self.assertNotIn("page", params("ListLogs"))


class StaticSource(unittest.TestCase):
    def test_ast_limits_and_grammar(self):
        for text in ("", "x" * (py.MAX_FILE + 1), "+ " * 70 + "1", "x=1\n" * 10000, "def !"):
            with self.assertRaises(InventoryError):
                py.parse(text)
        for expression in ("make_type()", "dict[int, str]", "str | bool", "module.field"):
            with self.assertRaises(InventoryError):
                py.annotation(ast.parse(expression, mode="eval").body)
        self.assertEqual(py.annotation(ast.parse("Optional[list[str]]", mode="eval").body), "Optional[list[str]]")

    def test_never_execute_or_evaluate_foreign_code(self):
        source = '''
raise AssertionError("not imported")
class API:
    async def lookup(self, *, id: unexpected()) -> Result:
        param_id = validate_path_param("id", id)
        res = self._request("GET", f"/things/{param_id}")
        return unmarshal_Result(res.json())
'''
        call = py.calls(py.parse(source))[("GET", "/things/{}")]
        with self.assertRaisesRegex(InventoryError, "annotation"):
            call.bindings()
        for change in ('{unexpected()}', '{param_id!r}', '{param_id:>5}', '{param_id.x}'):
            with self.assertRaises(InventoryError):
                py.calls(py.parse(source.replace("{param_id}", change)))
        with self.assertRaisesRegex(InventoryError, "duplicate"):
            py.calls(py.parse(source + source))

    def test_pinned_input_and_unsupported_package(self):
        for path in ("../billing/v2", "billing/v2/../v1", "billing/v2?query", "/absolute/v1"):
            with self.assertRaises(InventoryError):
                py.Client(path)
        with patch.dict(py.PINS, {"python": ("0" * 40, "0" * 64)}), self.assertRaises(InventoryError):
            py.Client("billing/v2")

    def test_unsupported_go_layouts(self):
        for text in ("not a field", "\tX *string", "\t// missing field", "\t// Precisely one of X must be set."):
            with self.assertRaises(InventoryError):
                structure(text)
        with self.assertRaises(InventoryError):
            check_type("uint64", "float")
        with self.assertRaises(InventoryError):
            localities("func Other() {}", "API", "zone")

    def test_method_or_param_drift(self):
        package = "billing/v2"
        file = "api/billing/v2/billing_sdk.go"
        src = go_files[file]
        client = py.Client(package)
        models = Models(package, src, client)
        row, code = next((r, b) for r, b in go.requests(src) if r["operation_id"] == "ListBudgets")
        call = client.calls[go.key(row)]
        for old, new in (('"page_size"', '"other"'), ("req.PageSize)", "req.Page)"),
                         ("var resp ListBudgetsResponse", "var resp Unknown"),
                         ("s.client.Do(scwReq, &resp", "s.client.Do(scwReq, nil")):
            with self.subTest(old=old), self.assertRaises(InventoryError):
                bindings(models, row, code.replace(old, new), call)

    def test_python_marshaller_drift(self):
        client = py.Client("billing/v2")
        fn = client.codecs["marshal_CreateBudgetRequest"]
        self.assertEqual(py.marshal_keys(fn)[0], {"consumption_limit", "enabled", "organization_id"})
        target = next(n for n in ast.walk(fn) if isinstance(n, ast.Subscript)
                      and isinstance(n.ctx, ast.Store) and py.constant(n.slice) == "enabled")
        target.slice = ast.Constant("different")
        with self.assertRaises(InventoryError):
            py.marshal_keys(fn)
        fn = client.codecs["unmarshal_Budget"]
        target = next(n for n in ast.walk(fn) if isinstance(n, ast.Call) and py.attr(n.func, "data", "get"))
        target.args[0] = ast.Constant("missing")
        with self.assertRaises(InventoryError):
            py.unmarshal_keys(fn)

    def test_cross_language_enum_drift(self):
        client = py.Client("billing/v2")
        models = Models("billing/v2", go_files["api/billing/v2/billing_sdk.go"], client)
        with patch.object(client, "enum", return_value=["unknown_type"]), self.assertRaises(InventoryError):
            models.enum("BudgetAlertNotificationType")

    def test_contrary_visibility_evidence_wins(self):
        for package, code in (("domain/v2beta1", "GetServiceInfo"), ("jobs/v1alpha2", "ListJobResources"),
                              ("k8s/v1", "GetNodeMetadata"), ("instance/v1", "setServer"),
                              ("iam/v1alpha1", "CreateJWT")):
            client = py.Client(package)
            call = next(c for c in client.calls.values() if py.simple(c.function.name) == py.simple(code))
            with self.assertRaises(InventoryError):
                ex.audience({"operation_id": code}, call, Review("new", 17, "none", ""))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(add_help=False)
    cli.add_argument("--control", type=Path, default=ex.DIRECTORY)
    args, rest = cli.parse_known_args()
    CONTROL = args.control
    unittest.main(argv=[sys.argv[0], *rest])
