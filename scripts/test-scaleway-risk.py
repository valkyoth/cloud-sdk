#!/usr/bin/env python3
"""Offline effect review, C3 reconciliation and fail-closed regressions."""

from collections import Counter
from copy import deepcopy
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check_scaleway_coverage as coverage
from scaleway_field_graph import canonical
from scaleway_inventory import load_json
from scaleway_ownership import operation_key
import scaleway_risk as risk
from scaleway_source_fetch import InventoryError


PROJECT = "account/v3/ProjectApi/GetProject"
AI = "generative_apis/v1/OpenaiApi/"
SECRET = "secret_manager/v1beta1/Api/"
INSTANCE = "instance/v2alpha1/Api/"


def setUpModule():
    global pairs, source, checked, contracts
    for target in ("check_scaleway_inventory.fetch", "scaleway_clients.fetch", "socket.create_connection"):
        guard = patch(target, side_effect=AssertionError("network not allowed"))
        guard.start()
        unittest.addModuleCleanup(guard.stop)
    coverage.build_parser()
    control = load_json(coverage.LOCK.read_bytes())
    pairs = list(coverage.schemas(control))
    guard = patch.object(coverage, "schemas", return_value=pairs)
    guard.start()
    unittest.addModuleCleanup(guard.stop)
    checked = risk.verify()
    source = {operation_key(e, r): (e, s, r, o) for e, s, r, o in risk._supported()}
    contracts = {c["id"]: c for c, _ in coverage.control_contracts(control)}


class Review(unittest.TestCase):
    def test_exact_denominator_and_owners(self):
        self.assertEqual(len(checked), 1602)
        self.assertEqual(checked.keys(), source.keys())
        supported = {k for k, c in contracts.items() if c["disposition"] == "supported"}
        self.assertEqual({k for k in supported if not k.endswith("/sse")}, checked.keys())
        self.assertEqual(Counter(c["disposition"] for c in contracts.values()),
                         {"supported": 1605, "unlisted-only": 74, "private": 8})
        self.assertEqual(sum(r["experimental"] for r in checked.values()), 142)
        self.assertEqual(Counter(r["risk"] for r in checked.values()), {
            "Read": 656, "Mutation": 231, "Destructive": 453, "BillableRead": 1,
            "BillableMutation": 155, "BillableDestructive": 106,
        })
        for key, record in checked.items():
            contract = contracts[key]
            self.assertEqual(record["experimental"], contract.get("stability") == "experimental", key)
            for field in ("owner", "method", "path"):
                self.assertEqual(record[field], contract[field], key)
        for key in ("artifactregistry/v1alpha1/Api/CreateNamespace", "vps/v1/VpsApi/CreateServer",
                    "webhosting/v1/ControlPanelApi/ListControlPanels",
                    "vpc/v2/RoutesWithNexthopApi/ListRoutesWithNexthop"):
            self.assertTrue(checked[key]["experimental"])

    def test_method_and_confirmation_guards(self):
        self.assertEqual(sum(r["method"] == "GET" for r in checked.values()), 659)
        self.assertEqual(sum(r["sensitive_read"] for r in checked.values()), 872)
        self.assertEqual(sum(r["precondition"] for r in checked.values()), 900)
        for key, record in checked.items():
            self.assertEqual(record["retry"], "Never", key)
            if record["risk"].endswith("Read"):
                self.assertIn(record["method"], {"GET", "HEAD"}, key)
                self.assertFalse(record["precondition"], key)
            if record["method"] == "DELETE":
                self.assertTrue(record["risk"].endswith("Destructive"), key)
            if record["risk"].endswith("Destructive"):
                self.assertTrue(record["precondition"], key)
        service = checked["dedibox/v1/Api/GetService"]
        self.assertEqual((service["method"], service["risk"]), ("PATCH", "Mutation"))
        self.assertTrue(service["sensitive_read"])

    def test_sensitive_data_and_one_time_material(self):
        self.assertFalse(checked[PROJECT]["sensitive_read"])
        for key in (
            "iam/v1alpha1/Api/GetJWT", "iam/v1alpha1/Api/ListJWTs", "iam/v1alpha1/Api/ListUsers",
            "iam/v1alpha1/Api/CreateAPIKey", "iam/v1alpha1/Api/ValidateUserMFAOTP",
            "functions/v1beta1/Api/GetFunctionUploadURL", "cockpit/v1/RegionalApi/GetToken",
            "domain/v2beta1/Api/GetDNSZoneTsigKey", "domain/v2beta1/RegistrarApi/GetDomainAuthCode",
            "billing/v2/Api/GetBudget", "dedibox/v1/BillingApi/GetInvoice", "lb/v1/ZonedApi/ListSubscriber",
            "webhosting/v1/HostingApi/GetHosting", "webhosting/v1/HostingApi/CreateSession",
            "rdb/v1/Api/GetDatabaseBackup", "k8s/v1/Api/GetClusterKubeConfig",
            "edge_services/v1beta1/Api/CheckPEMChain", "key_manager/v1alpha1/Api/GenerateDataKey",
        ):
            self.assertTrue(checked[key]["sensitive_read"], key)

    def test_ephemeral_data_and_key_requests(self):
        for name in ("AccessSecretVersion", "AccessSecretVersionByPath"):
            record = checked[SECRET + name]
            self.assertEqual((record["method"], record["risk"], record["reason"]),
                             ("GET", "BillableDestructive", "consume-expiring-secret"))
            self.assertTrue(record["sensitive_read"] and record["precondition"])
        self.assertEqual(checked[SECRET + "CreateSecretVersion"]["reason"], "rotate-or-disable-version")
        self.assertEqual(checked["key_manager/v1alpha1/Api/GetPublicKey"]["risk"], "BillableRead")
        self.assertEqual(checked["key_manager/v1alpha1/Api/Decrypt"]["risk"], "BillableMutation")

    def test_cost_and_worst_case_effects(self):
        for expected, keys in {
            "Mutation": ["mnq/v1beta1/SnsApi/ActivateSns", "account/v3/ContractApi/CheckContractSignature"],
            "Destructive": [
                INSTANCE + "StopServer", "domain/v2beta1/Api/UpdateDNSZoneRecords",
                "vpc/v2/Api/EnableDHCP", "vpc/v2/Api/EnableCustomRoutesPropagation",
                "transactional_email/v1alpha1/Api/CreateDomain", "mnq/v1beta1/SnsApi/DeactivateSns",
            ],
            "BillableMutation": [
                "artifactregistry/v1alpha1/Api/CreateNamespace", "vps/v1/VpsApi/CreateServer",
                INSTANCE + "StartSpotServer", "rdb/v1/Api/CreateInstanceFromSnapshot",
            ],
            "BillableDestructive": [
                "account/v3/ContractApi/CreateContractSignature", "account/v3/ContractApi/ValidateContractSignature",
                "inference/v1/Api/CreateDeployment", "k8s/v1/Api/ReplaceNode", "vps/v1/VpsApi/ManageServerPower",
                "block/v1/Api/UpdateVolume", "rdb/v1/Api/UpgradeInstance", "instance/v1/Api/ServerAction",
                "audit_trail/v1alpha1/Api/UpdateTrail", "autoscaling/v1alpha2/Api/RefreshGroup",
                "functions/v1beta1/Api/UpdateFunction", "webhosting/v1/HostingApi/UpdateHosting",
            ],
        }.items():
            for key in keys:
                self.assertEqual(checked[key]["risk"], expected, key)

    def test_ai_and_streams_use_same_source(self):
        streams = {k.removesuffix("/sse") for k in contracts if k.endswith("/sse")}
        self.assertEqual(len(streams), 3)
        for key in streams:
            self.assertTrue(key.startswith(AI))
            self.assertEqual(checked[key]["risk"], "BillableMutation")
            self.assertNotIn(key + "/sse", checked)
        for name in ("AudioTranscription", "Batch", "ChatCompletion", "Embedding", "Rerank", "Response"):
            record = checked[AI + "create" + name]
            self.assertEqual(record["risk"], "BillableMutation")
            self.assertTrue(record["sensitive_read"])
        self.assertTrue(checked[AI + "getBatch"]["sensitive_read"])
        self.assertEqual(checked[AI + "listModels"]["risk"], "Read")
        self.assertTrue(checked[AI + "cancelBatch"]["risk"].endswith("Destructive"))

    def test_experimental_sensitivity_markers(self):
        marked = set()
        for key, (entry, schema, row, _) in source.items():
            if entry.get("experimental"):
                graph = risk.operation_graph(schema, row["path"], row["method"])
                if any(attributes.get("x-sensitive") for attributes in graph.values()):
                    marked.add(key)
                    self.assertTrue(checked[key]["sensitive_read"], key)
        self.assertIn("dataviz/v1alpha1/Api/CreateDeployment", marked)
        self.assertIn("billing/v2/Api/GetBudget", marked)


class Binding(unittest.TestCase):
    def test_generator_returns_fresh_exact_fields(self):
        result = risk.effect(*source[PROJECT])
        self.assertEqual(result, dict(risk="Read", sensitive_read=False, precondition=False,
                                      retry="Never", reason="inventory"))
        result["retry"] = "Automatic"
        self.assertEqual(risk.effect(*source[PROJECT])["retry"], "Never")

    def test_no_unknown_operation_default(self):
        entry, schema, row, op = source[PROJECT]
        for name in ("GetProjectV2", "GetProject/sse", "getproject"):
            with self.assertRaisesRegex(InventoryError, "missing risk"):
                risk.effect(entry, schema, row | {"operation_id": name}, op)
        with self.assertRaisesRegex(InventoryError, "wrong operation"):
            risk.effect(entry, schema, row, op | {"description": "changed"})
        with self.assertRaisesRegex(InventoryError, "unknown or unsupported"):
            risk.inspect_source("account/v3/IsoCodeApi/ListCountries")

    def test_unsupported_and_changed_scope(self):
        entry, schema, row, op = source[PROJECT]
        for disposition in ("private", "unlisted-only", "unresolved", "data-plane-review"):
            with self.assertRaisesRegex(InventoryError, "supported"):
                risk.effect(entry | {"disposition": disposition}, schema, row, op)
        for change in ({"schema_url": "https://example.invalid"}, {"experimental": True},
                       {"visibility": "unlisted"}):
            with self.assertRaisesRegex(InventoryError, "stale"):
                risk.effect(entry | change, schema, row, op)
        with self.assertRaisesRegex(InventoryError, "unresolved"):
            with patch.object(coverage, "schemas", return_value=[(entry | {"disposition": "unknown"}, schema)]):
                list(risk._supported())


    def test_paths_verbs_and_ownership_changes(self):
        for field in ("path", "method", "owner_candidates", "deprecated"):
            entry, schema, row, op = deepcopy(source[PROJECT])
            if field == "path":
                before = row["path"]
                row["path"] = before + "/other"
                schema["paths"][row["path"]] = schema["paths"].pop(before)
            if field == "method":
                row["method"] = "POST"
                schema["paths"][row["path"]]["post"] = op
            if field == "owner_candidates":
                row["owner_candidates"] = [15]
            if field == "deprecated":
                row["deprecated"] = True
            with self.subTest(field), self.assertRaisesRegex(InventoryError, "stale"):
                risk.effect(entry, schema, row, op)

    def test_graph_and_source_changes(self):
        for field in ("summary", "description", "security", "servers", "nested", "shared", "info"):
            entry, schema, row, op = deepcopy(source[PROJECT])
            if field in {"summary", "description"}:
                op[field] = "changed"
            if field == "security":
                op["security"] = []
            if field == "servers":
                schema["servers"][0]["url"] = "https://example.invalid"
            if field == "nested":
                shape = schema["components"]["schemas"]["scaleway.account.v3.Project"]
                shape["properties"]["new_credential"] = {"type": "string"}
            if field == "shared":
                schema["paths"][row["path"]]["description"] = "changed"
            if field == "info":
                schema["info"]["title"] = "changed"
            with self.subTest(field), self.assertRaisesRegex(InventoryError, "stale"):
                risk.effect(entry, schema, row, op)

    def test_expiry_action_and_sdk_preconditions_are_bound(self):
        args = deepcopy(source[SECRET + "AccessSecretVersion"])
        shape = args[1]["components"]["schemas"]["scaleway.secret_manager.v1beta1.EphemeralPolicy.Action"]
        shape["enum"].remove("delete")
        with self.assertRaisesRegex(InventoryError, "stale"):
            risk.effect(*args)
        args = deepcopy(source[INSTANCE + "StartSpotServer"])
        args[3]["x-preconditions"] = "changed"
        with self.assertRaisesRegex(InventoryError, "stale"):
            risk.effect(*args)

    def test_changed_set_fails_both_directions(self):
        for rows, reason in (([], "stale"), ([source[PROJECT]] * 2, "duplicate risk operation")):
            with patch.object(risk, "_supported", return_value=rows), self.assertRaisesRegex(InventoryError, reason):
                risk.verify()
        extra = deepcopy(source[PROJECT])
        extra[2]["operation_id"] = "AnotherProject"
        with patch.object(risk, "_supported", return_value=[source[PROJECT], extra]):
            with self.assertRaisesRegex(InventoryError, "duplicate risk route"):
                risk.verify()

    def test_inspection_is_not_approval(self):
        info = risk.inspect_source(SECRET + "AccessSecretVersion")
        self.assertTrue(info["description"])
        self.assertEqual(set(info["source"]), set(risk.SOURCE_FIELDS))
        self.assertTrue(set(info["source"]).isdisjoint(risk.EFFECT_FIELDS))
        self.assertEqual(info["source"]["source_sha256"], checked[SECRET + "AccessSecretVersion"]["source_sha256"])


class Manifest(unittest.TestCase):
    def test_strict_record_contract(self):
        for change in (
            {"risk": "Maybe"}, {"reason": "guess"}, {"method": "POST"}, {"method": "TRACE"},
            {"risk": "BillableMutation"}, {"sensitive_read": 0}, {"sensitive_read": True},
            {"experimental": 1}, {"precondition": True}, {"precondition": 0}, {"owner": True},
            {"owner": 0}, {"source_sha256": "F" * 64}, {"retry": "Safe"}, {"retry": None},
            {"path": "/x/../y"}, {"id": "../other"}, {"extra": "unreviewed"},
        ):
            with self.subTest(change), self.assertRaises(InventoryError):
                risk._validate(checked[PROJECT] | change)
        for key in checked[PROJECT]:
            incomplete = checked[PROJECT].copy()
            del incomplete[key]
            with self.assertRaises(InventoryError):
                risk._validate(incomplete)

    def test_unsafe_weakening_cannot_pass_even_after_repin(self):
        for key, change in (
            (SECRET + "AccessSecretVersion", {"sensitive_read": False}),
            ("rdb/v1/Api/UpdateDatabaseBackup", {"sensitive_read": False}),
            ("iam/v1alpha1/Api/ListUsers", {"sensitive_read": False}),
            (AI + "createChatCompletion", {"sensitive_read": False}),
            ("account/v3/ProjectApi/DeleteProject", {"risk": "Mutation", "reason": "create-or-annotate"}),
            (INSTANCE + "StopServer", {"precondition": False}),
            (INSTANCE + "StartServer", {"precondition": False}),
            ("iam/v1alpha1/Api/CreateAPIKey", {"precondition": False}),
        ):
            with self.subTest(key), self.assertRaises(InventoryError):
                risk._validate(checked[key] | change)

    def test_unexpected_files_and_bad_digest(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            first = sorted(risk.PINS)[0]
            (folder / first).write_bytes(b"{}\n")
            with self.assertRaisesRegex(InventoryError, "hash mismatch"):
                risk._read_manifest(folder)
            (folder / "extra").touch()
            with self.assertRaisesRegex(InventoryError, "unreviewed risk file"):
                risk._read_manifest(folder)

    def test_missing_linked_and_oversized_source(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            first = sorted(risk.PINS)[0]
            with self.assertRaises(ValueError):
                risk._read_manifest(folder)
            target = folder / first
            target.symlink_to(risk.DIRECTORY / first)
            with self.assertRaises(ValueError):
                risk._read_manifest(folder)
            target.unlink()
            target.write_bytes(b"x" * (256 * 1024 + 1))
            with self.assertRaisesRegex(ValueError, "exceeds"):
                risk._read_manifest(folder)

    def test_canonical_json_and_sorted_unique_membership(self):
        line = canonical(checked[PROJECT]) + b"\n"
        previous = canonical(checked["account/v3/ProjectApi/DeleteProject"]) + b"\n"
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            filename = "sample.jsonl"
            for count, raw in (
                (1, line + line), (2, line + line), (2, line + previous), (1, line[:-1]),
                (1, b'{"id":"duplicate",' + line[1:]), (1, b" " + line), (1, b"\n"),
                (1, b"x" * 4097 + b"\n"),
            ):
                (folder / filename).write_bytes(raw)
                pins = {filename: (count, hashlib.sha256(raw).hexdigest())}
                with patch.object(risk, "PINS", pins), self.assertRaises(InventoryError):
                    risk._read_manifest(folder)


if __name__ == "__main__":
    unittest.main()
