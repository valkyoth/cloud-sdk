#!/usr/bin/env python3
"""Offline, whole-ledger tests for Scaleway control body presence."""

from __future__ import annotations

import ast
from collections import Counter
from copy import deepcopy
from pathlib import Path
import unittest
from unittest.mock import patch

import check_scaleway_coverage as coverage
from scaleway_control_wire import body_groups
from scaleway_field_graph import fingerprint
from scaleway_inventory import load_json
from scaleway_ownership import operation_key
from scaleway_pagination import deref
import scaleway_required as review
import scaleway_required_audit as audit
from scaleway_required_review import CANDIDATES, PROSE
import scaleway_required_sdk as sdk
from scaleway_source_fetch import InventoryError
from scaleway_supplement_types import ANNOTATION, enriched


def setUpModule():
    global inputs, records, before, documents
    for target in ("socket.socket.connect", "socket.create_connection", "check_scaleway_inventory.fetch",
                   "scaleway_clients.fetch", "scaleway_source_fetch.fetch"):
        guard = patch(target, side_effect=AssertionError("network not allowed"))
        guard.start()
        unittest.addModuleCleanup(guard.stop)
    coverage.build_parser()
    pairs = list(coverage.schemas(load_json(coverage.LOCK.read_bytes())))
    documents = [[entry, schema] for entry, schema in pairs]
    before = fingerprint(documents)
    with patch.object(coverage, "schemas", return_value=pairs):
        records = {record["id"]: record for record in audit.verify()}
    inputs = {}
    for entry, schema in pairs:
        if entry["disposition"] != "supported" or entry["interface"] == "OpenaiApi":
            continue
        for row in entry["operations"]:
            op = schema["paths"][row["path"]][row["method"].lower()]
            inputs[operation_key(entry, row)] = entry, schema, row, op


def additional(key: str) -> set[str]:
    return review.required_fields(*inputs[key])


def fields(key: str) -> dict:
    return records[key]["fields"]


class Coverage(unittest.TestCase):
    def test_cdrom_option_does_not_make_a_boot_device_mandatory(self):
        for action in ("CreateServer", "UpdateServer", "CreateTemplate", "UpdateTemplate"):
            key = "instance/v2alpha1/Api/" + action
            with self.subTest(operation=key):
                decision = fields(key)["cdrom_option"]
                self.assertEqual(decision["decision"], "hold")
                self.assertEqual(decision["reason"], "schema-default")
                self.assertFalse(decision["nullable"])
                self.assertNotIn("cdrom_option", records[key]["declared"])

    def test_denominator_and_evidence(self):
        rows = list(records.values())
        self.assertEqual(inputs.keys(), records.keys())
        self.assertEqual(len(review.DOCUMENTS), 98)
        self.assertEqual(audit.binding(rows), audit.REVIEWED)
        summary = audit.summarize(rows)
        self.assertEqual(summary["operations"], 1591)
        self.assertEqual(summary["experimental"], 142)
        self.assertEqual(summary["fields"], 2338)
        self.assertEqual(summary["bodies"], {"json": 616, "empty-json": 100, "raw": 1, "absent": 874})
        self.assertEqual(summary["declared"], 405)
        self.assertEqual(summary["affected"], 154)
        self.assertEqual(summary["first_required"], 139)
        self.assertEqual(summary["additional"], 243)
        self.assertEqual(summary["python_candidates"], 339)
        self.assertEqual(summary["sdk_only"], 12)
        self.assertEqual(sum(bool(x.get("go_model")) for x in rows), 612)
        self.assertEqual(sum(bool(x.get("ts_model")) for x in rows), 611)
        self.assertFalse(any(x["additional"] for x in rows if x["experimental"]))
        self.assertEqual(sum(len(x["declared"]) for x in rows if x["experimental"]), 70)
        self.assertEqual(sum(len(x["declared"]) for x in rows if not x["experimental"]), 335)
        self.assertEqual(fingerprint(documents), before)

    def test_all_entries_are_top_level_only(self):
        seen = Counter()
        for key, (entry, schema, row, op) in inputs.items():
            additions = review.required_fields(entry, schema, row, op)
            self.assertEqual(sorted(additions), records[key]["additional"])
            node = review.body(schema, op)
            groups = body_groups(node)
            self.assertTrue(additions <= node.get("properties", {}).keys())
            self.assertTrue(additions.isdisjoint(node.get("required", [])))
            for group in groups["mandatory"] + groups["exclusive"]:
                self.assertTrue(additions.isdisjoint(group))
                seen["choice"] += len(group)
            if not node.get("properties"):
                self.assertFalse(additions)
            for name in additions:
                proof = fields(key)[name]
                if proof["default"]:
                    seen["default"] += 1
                    self.assertIn((key, name), {("rdb/v1/Api/SetPrivilege", "permission"),
                                                ("functions/v1beta1/Api/CreateFunction", "runtime")})
                if not proof.get("python_required"):
                    seen["override"] += 1
                else:
                    self.assertTrue(proof["sample"])
                    self.assertFalse(proof["private"])
        self.assertEqual(seen, {"choice": 242, "default": 2, "override": 17})

    def test_no_aliasing_or_online_evidence_at_lookup(self):
        key = "rdb/v1/Api/CreateUser"
        with patch.object(sdk, "Evidence", side_effect=AssertionError("expensive lookup")), \
             patch.object(coverage, "schemas", side_effect=AssertionError("denominator reload")):
            result = additional(key)
            self.assertIs(type(result), set)
            result.clear()
            self.assertEqual(additional(key), {"name", "password", "is_admin"})

    def test_presence_and_nullability_are_independent(self):
        nullable = {(key, name, field["decision"]) for key, row in records.items()
                    for name, field in row["fields"].items()
                    if field["nullable"] and field["decision"] != "hold"}
        self.assertEqual(nullable, {
            ("domain/v2beta1/Api/UpdateDNSZone", "new_dns_zone", "declared"),
            ("environmental_footprint/v1alpha1/UserApi/DownloadImpactReport", "date", "declared"),
            ("qaas/v1alpha1/Api/CreateProcess", "platform_id", "declared"),
            ("qaas/v1alpha1/Api/CreateProcess", "application_id", "declared"),
            ("rdb/v1/Api/CreateDatabaseBackup", "expires_at", "add"),
        })

    def test_all_sdk_candidates_have_exact_decisions(self):
        observed = {key: {k: v["reason"] for k, v in record["fields"].items()
                          if v.get("python_required") and v["decision"] != "declared"}
                    for key, record in records.items()}
        self.assertEqual({k: v for k, v in observed.items() if v}, CANDIDATES)
        self.assertEqual(len(CANDIDATES), 194)
        for key, reasons in PROSE.items():
            for field, decision in reasons.items():
                self.assertEqual(fields(key)[field]["reason"], decision)


class Decisions(unittest.TestCase):
    def test_declared_fields_never_repeated(self):
        self.assertFalse(additional("containers/v1/Api/CreateContainer"))
        self.assertEqual(additional("containers/v1beta1/Api/CreateContainer"), {"name", "namespace_id"})
        self.assertFalse(additional("instance/v1/Api/CreateServer"))
        self.assertEqual(additional("instance/v2alpha1/Api/CreateServer"), {"name", "server_type"})
        self.assertFalse(additional("artifactregistry/v1alpha1/Api/CreateRegistry"))
        self.assertFalse(additional("vps/v1/VpsApi/CreateServer"))

    def test_catalog_only_bodies(self):
        key = "generative_apis/v1/Api/SetConsumptionLimits"
        self.assertEqual(additional(key), {"model_id", "project_id", "limits"})
        self.assertFalse(fields(key)["limits"]["sample"])
        for name in ("iam/v1alpha1/Api/CheckPermissions", "inference/v1/Api/VerifyModel",
                     "instance/v1/Api/SetVolume", "instance/v1/Api/SetServerUserData"):
            self.assertFalse(additional(name))
        self.assertEqual(records["instance/v1/Api/SetServerUserData"]["body"], "raw")

    def test_traceability_and_independent_choices(self):
        record = records["iam/v1alpha1/Api/CreateAPIKey"]
        self.assertTrue(record["source"].endswith("/iam/v1alpha1/schema.yml"))
        self.assertEqual(record["go_file"], "api/iam/v1alpha1/iam_sdk.go")
        self.assertEqual(record["python_method"], "create_api_key")
        self.assertEqual(record["groups"]["mandatory"], [["application_id", "user_id"]])
        self.assertEqual(record["additional"], ["description"])
        optional = records["audit_trail/v1alpha1/Api/CreateExportJob"]
        self.assertEqual(optional["groups"], {"mandatory": [], "exclusive": [["s3"]]})
        self.assertNotIn("s3", optional["additional"])

    def test_required_text_outweighs_configuration_shortcuts(self):
        self.assertEqual(additional("audit_trail/v1alpha1/Api/CreateExportJob"), {"name", "organization_id"})
        self.assertEqual(additional("mailbox/v1alpha1/Api/CreateDomain"), {"name", "project_id"})
        for version in ("v1", "v1alpha1"):
            self.assertEqual(additional(f"mongodb/{version}/Api/CreateInstance"), {"name", "project_id"})
        self.assertEqual(additional("rdb/v1/Api/CreateDatabaseBackup"), {"name", "expires_at"})
        self.assertEqual(additional("rdb/v1/Api/SetPrivilege"), {"database_name", "user_name", "permission"})
        self.assertEqual(additional("lb/v1/ZonedApi/CreateAcl"), {"match"})
        self.assertEqual(additional("iam/v1alpha1/Api/CreateAPIKey"), {"description"})
        self.assertFalse(additional("iam/v1alpha1/Api/CreateApplication"))

    def test_function_and_container_quickstarts(self):
        create = "functions/v1beta1/Api/CreateFunction"
        self.assertEqual(additional(create), {"name", "namespace_id", "runtime"})
        self.assertTrue(fields(create)["name"]["generated"])
        self.assertTrue(fields(create)["runtime"]["default"])
        other = "containers/v1beta1/Api/CreateContainer"
        self.assertEqual(additional(other), {"name", "namespace_id"})
        for field in ("http_option", "protocol", "privacy", "secret_environment_variables"):
            self.assertEqual(fields(other)[field]["decision"], "hold")

    def test_all_prose_overrides_have_explicit_support(self):
        phrases = {
            "audit_trail/v1alpha1/Api/CreateExportJob": "requires the organization ID",
            "lb/v1/ZonedApi/CreateAcl": "and a match rule",
            "mailbox/v1alpha1/Api/CreateDomain": "must specify a `project_id`",
            "rdb/v1/Api/CreateDatabaseBackup": "`name` and `expires_at` parameters",
            "rdb/v1/Api/SetPrivilege": "and `permission` in the request body",
            "transactional_email/v1alpha1/Api/CreateDomain": "`project_id` and `domain_name`",
            "transactional_email/v1alpha1/Api/CreateEmail": "and the `project_id` to send",
        }
        for key, phrase in phrases.items():
            self.assertIn(phrase, inputs[key][3]["description"])
        extra = {
            "functions/v1beta1/Api/CreateFunction": "except the ones marked with `nullable` are **required**",
            "generative_apis/v1/Api/SetConsumptionLimits": "must contain the `model_id` and `project_id`",
        }
        for key, phrase in extra.items():
            self.assertIn(phrase, inputs[key][1]["info"]["description"])
        for version in ("v1", "v1alpha1"):
            key = f"mongodb/{version}/Api/CreateInstance"
            intro = inputs[key][1]["info"]["description"]
            for name in ("name", "project_id"):
                self.assertRegex(intro, rf"`{name}`\s*\|\s*\*\*REQUIRED\*\*")
            extra[key] = "creation table"
        self.assertEqual({key for key, decisions in PROSE.items()
                          if review.ADD.intersection(decisions.values())}, phrases.keys() | extra.keys())

    def test_generated_defaults_and_flags_are_not_general_requirements(self):
        self.assertEqual(additional("apple_silicon/v1alpha1/Api/CreateServer"), {"type"})
        self.assertEqual(additional("block/v1/Api/CreateSnapshot"), {"volume_id"})
        self.assertEqual(additional("baremetal/v1/Api/UpdateServerCommitment"), {"auto_renewal"})
        for key, field in (
            ("key_manager/v1alpha1/Api/CreateKey", "unprotected"),
            ("key_manager/v1alpha1/Api/GenerateDataKey", "without_plaintext"),
            ("file/v1alpha1/Api/CreateFileSystem", "size"),
            ("redis/v1/Api/CreateCluster", "tls_enabled"),
            ("rdb/v1/Api/CreateInstance", "is_ha_cluster"),
            ("rdb/v1/Api/CreateInstance", "volume_size"),
            ("lb/v1/ZonedApi/CreateBackend", "sticky_sessions_cookie_name"),
            ("registry/v1/Api/CreateNamespace", "is_public"),
            ("webhosting/v1/HostingApi/CreateHosting", "domain"),
            ("transactional_email/v1alpha1/Api/CreateEmail", "html"),
        ):
            self.assertTrue(fields(key)[field]["python_required"])
            self.assertNotIn(field, additional(key))
        self.assertFalse(additional("instance/v1/Api/SetSecurityGroupRule"))
        self.assertTrue(fields("instance/v1/Api/SetSecurityGroupRule")["id"]["private"])

    def test_go_omission_is_not_a_requiredness_signal(self):
        key = "instance/v1/Api/AttachServerVolume"
        self.assertEqual(additional(key), {"volume_id"})
        self.assertTrue(fields(key)["volume_id"]["omit_empty"])
        self.assertFalse(fields("k8s/v1/Api/CreateCluster")["tags"]["omit_empty"])
        self.assertNotIn("tags", additional("k8s/v1/Api/CreateCluster"))
        self.assertFalse(additional("lb/v1/ZonedApi/MoveRegionalIpamIP"))

    def test_extras_remain_out_of_scope(self):
        self.assertEqual(records["containers/v1beta1/Api/CreateTrigger"]["sdk_only"], ["sqs_config"])
        self.assertEqual(records["lb/v1/ZonedApi/AttachPrivateNetwork"]["sdk_only"],
                         ["dhcp_config", "ipam_config", "static_config"])
        for record in records.values():
            self.assertTrue(set(record["sdk_only"]).isdisjoint(record["fields"]))


class Drift(unittest.TestCase):
    def test_unknown_scope_and_wrong_operation(self):
        entry, schema, row, op = inputs["rdb/v1/Api/CreateUser"]
        for invalid in (entry | {"disposition": "excluded"}, entry | {"interface": "OpenaiApi"},
                        entry | {"experimental": True}, entry | {"family": "other"},
                        entry | {"schema_url": "unreviewed"}):
            with self.assertRaises(InventoryError):
                review.required_fields(invalid, schema, row, op)
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row | {"operation_id": "Other"}, op)
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row, inputs["rdb/v1/Api/CreateSnapshot"][-1])

    def test_body_and_introduction_drift(self):
        for change in ({"default": "implicit"}, {"readOnly": True}, {"deprecated": True},
                       {"type": ["string", "null"]}, {"x-one-of": "renamed"}, {"description": "Optional"}):
            entry, schema, row, op = deepcopy(inputs["rdb/v1/Api/CreateUser"])
            review.body(schema, op)["properties"]["name"].update(change)
            with self.assertRaisesRegex(InventoryError, "review needed"):
                review.required_fields(entry, schema, row, op)
        entry, schema, row, op = deepcopy(inputs["generative_apis/v1/Api/SetConsumptionLimits"])
        schema["info"]["description"] = ""
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row, op)

    def test_referenced_enum_and_declared_required_drift(self):
        entry, schema, row, op = deepcopy(inputs["rdb/v1/Api/SetPrivilege"])
        enum = review.body(schema, op)["properties"]["permission"]
        deref(schema, enum)["default"] = "other"
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row, op)
        entry, schema, row, op = deepcopy(inputs["containers/v1/Api/CreateContainer"])
        review.body(schema, op)["required"].remove("name")
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row, op)

    def test_even_an_empty_verdict_is_pinned(self):
        entry, schema, row, op = deepcopy(inputs["instance/v1/Api/GetServerUserData"])
        op["requestBody"] = {"content": {"application/json": {"schema": {"type": "object"}}}}
        with self.assertRaises(InventoryError):
            review.required_fields(entry, schema, row, op)

    def test_forged_projection_fails(self):
        entry, schema, row, _ = inputs["instance/v1/Api/SetVolume"]
        projected = enriched(entry, schema)
        op = projected["paths"][row["path"]][row["method"].lower()]
        prop = review.body(projected, op)["properties"]["tags"]
        self.assertIn(ANNOTATION, prop)
        self.assertEqual(review.required_fields(entry, projected, row, op), set())
        prop["items"] = {"type": "boolean"}
        with self.assertRaises(InventoryError):
            review.required_fields(entry, projected, row, op)

    def test_invalid_manual_decisions_never_admitted(self):
        for key, name, reason in (
            ("rdb/v1/Api/CreateUser", "name", "unknown"),
            ("rdb/v1/Api/CreateUser", "not_a_field", "operand"),
            ("iam/v1alpha1/Api/CreateAPIKey", "application_id", "operand"),
            ("containers/v1/Api/CreateContainer", "name", "operand"),
            ("rdb/v1/Api/CreateInstance", "high_availability_mode", "operand"),
            ("file/v1alpha1/Api/CreateFileSystem", "size", "operand"),
        ):
            with self.subTest(key=key, field=name), patch.dict(CANDIDATES, {key: {name: reason}}):
                with self.assertRaises(InventoryError):
                    additional(key)
        key = "iam/v1alpha1/Api/CreateAPIKey"
        with patch.dict(PROSE, {key: {"description": "conditional"}}), self.assertRaises(InventoryError):
            additional(key)

    def test_evidence_digest_detects_changed_reason_or_rev(self):
        rows = deepcopy(list(records.values()))
        row = next(r for r in rows if r["additional"])
        row["fields"][row["additional"][0]]["reason"] = "flag"
        with patch.object(audit, "collect", return_value=rows), self.assertRaises(InventoryError):
            audit.verify()
        with patch.object(sdk.go, "REVISION", "0" * 40):
            self.assertNotEqual(audit.binding(list(records.values())), audit.REVIEWED)


class StaticSources(unittest.TestCase):
    def test_json_sample_is_not_executed(self):
        def sample(source):
            return audit.sample_keys({"x-codeSamples": [{"lang": "cURL", "source": source}]})
        self.assertEqual(sample("untrusted -d '{\"key\":\"$variable\"}' trailing"), {"key"})
        for value in ("hello", "x -d '{}'' -d '{}'", "x -d '[]'", "x -d '{}x'", "x" * 16385):
            with self.assertRaises(InventoryError):
                sample(value)

    def test_static_rejections(self):
        for source in ("name or other()", "name or random_name(prefix=variable)", "arbitrary()"):
            expr = ast.parse(source, mode="eval").body
            with self.assertRaises(InventoryError):
                sdk._generated(expr, "name")
        fn = ast.parse("def f():\n if request.name is not None:\n  output['tag'] = request.name").body[0]
        with self.assertRaises(InventoryError):
            sdk._writes(fn)

    def test_untrusted_archive_rejected_before_decompression(self):
        with patch.object(sdk.tarfile, "open", side_effect=AssertionError("opened archive")):
            with self.assertRaisesRegex(InventoryError, "unreviewed TypeScript archive"):
                sdk.typescript(Path(__file__))

    def test_typescript_optional_markers_and_comment_examples(self):
        text = "export type SomeRequest = {\n  id: string\n  /**\n}\n */\n  zoneId?: number\n}\n"
        self.assertEqual(sdk._ts_fields(text), {"SomeRequest": {"id": True, "zoneid": False}})
        with self.assertRaises(InventoryError):
            sdk._ts_fields(text + text)
        with self.assertRaises(InventoryError):
            sdk._ts_fields(text.replace("zoneId", "ID"))


if __name__ == "__main__":
    unittest.main()
