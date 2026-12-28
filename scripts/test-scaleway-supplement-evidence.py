#!/usr/bin/env python3
"""Offline regression tests for the supplemental Scaleway scope evidence."""

from copy import deepcopy
import unittest
from unittest.mock import patch

import scaleway_supplement_evidence as e
from scaleway_source_fetch import InventoryError


def setUpModule():
    block = patch("check_scaleway_inventory.fetch", side_effect=AssertionError("unexpected network"))
    block.start()
    unittest.addModuleCleanup(block.stop)


class GuestEvidence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.records = e.load_json(e.read(e.SDK / "sources.json"))["sources"]
        cls.source = e.archived(e.Sources(e.SDK), cls.records, e.RAW + e.GUEST, e.GUEST_SHA).decode()

    def test_exact_pins_required(self):
        pin = next(r for r in self.records if r["url"] == e.RAW + e.GUEST)
        for records in [[], [pin, pin], [pin | {"sha256": "0" * 64}], [pin | {"size_bytes": 1}]]:
            with self.subTest(records=records), self.assertRaises(InventoryError):
                e.archived(e.Sources(e.SDK), records, pin["url"], e.GUEST_SHA)

    def test_context_operations_not_wrappers_or_discovery(self):
        calls = e.guest_methods(self.source)
        self.assertEqual([(v["method"], v["path"], v["response"]) for v in calls], [
            ("GET", "/conf?format=json", "Metadata"),
            ("GET", "/user_data?format=json", "UserData"),
            ("GET", "/user_data/{key}", "bytes"),
            ("PATCH", "/user_data/{key}", "discarded"),
            ("DELETE", "/user_data/{key}", "discarded"),
        ])
        self.assertEqual([v["line"] for v in calls], [123, 281, 310, 337, 364])
        self.assertEqual([v["wrapper_line"] for v in calls], [487, 478, 469, 460, 451])
        self.assertTrue(all(v["status"] == 200 and v["name"] == v["wrapper"] + "WithContext"
                            for v in calls))
        self.assertEqual([v["name"] for v in calls if v["request"]], ["SetUserDataWithContext"])

    def test_changed_request_or_wrapper(self):
        for old, new in [
            ("GetMetadataWithContext(ctx context", "Renamed(ctx context"),
            ("http.MethodPatch", "http.MethodPost"), ("/conf?format=json", "/conf"),
            ("/user_data?format=json", "/user_data"), ('"/user_data/" + key', '"/other/" + key'),
            ("http.StatusOK", "http.StatusNoContent"), ("text/plain", "application/json"),
            ("json.Unmarshal(body, userdata)", "json.Unmarshal(body, other)"),
            ("return meta.DeleteUserDataWithContext(", "return meta.GetUserDataWithContext("),
        ]:
            with self.subTest(old=old):
                self.assertIn(old, self.source)
                with self.assertRaises(InventoryError):
                    e.guest_methods(self.source.replace(old, new))
        for extra in ["NewGuestCall", "GetMetadataWithContext"]:
            with self.subTest(extra=extra), self.assertRaises(InventoryError):
                e.guest_methods(self.source + "\nfunc (meta *MetadataAPI) " + extra + "() {\n}\n")

    def test_local_fields_include_untagged_and_literal_sdk_names(self):
        fields = e.guest_fields(self.source)
        meta = fields["Metadata"]
        self.assertEqual(len(meta), 34)
        self.assertEqual(meta["bootscript"]["fields"]["publc"]["name"], "Public")
        self.assertNotIn("omitempty", meta["FileSystems"])
        self.assertEqual(meta["image"]["type"], "Image")
        self.assertEqual(meta["public_ips_v6"]["type"], "[]MetadataIP")
        self.assertEqual(fields["MetadataIP"]["tags"]["type"], "[]string")
        self.assertEqual(fields["UserData"]["user_data"]["type"], "[]string")
        self.assertEqual(meta["volumes"]["fields"]["server"]["fields"]["id"]["type"], "string")

        def count(items):
            return len(items) + sum(count(node.get("fields", {})) for node in items.values())

        self.assertEqual({name: count(items) for name, items in fields.items()},
                         {"MetadataIP": 8, "UserData": 1, "Metadata": 99})

    def test_unknown_model_shapes(self):
        for source in [self.source.replace("json:\"hostname,", "json:\"name,"),
                       self.source.replace("type UserData struct", "type Another struct"),
                       self.source.replace("FileSystems", "Another"),
                       self.source * 3]:
            with self.assertRaises(InventoryError):
                e.guest_fields(source)


class RemoteBoundary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = e.evidence()
        cls.expected = cls.report["remote_control"]
        cls.rows = [row for line in e.read(e.DIRECTORY / "contracts.jsonl").splitlines()
                    if (row := e.load_json(line))["id"] in cls.expected]

    def test_control_only(self):
        self.assertEqual(len(self.rows), 11)
        self.assertEqual(sum(r["owner"] == 16 for r in self.rows), 7)
        for row in self.rows:
            if row["id"].startswith("instance/"):
                self.assertIn("/zones/{zone}/servers/{server_id}/", row["path"])
                self.assertEqual(row["responses"], ["200" if row["method"] == "GET" else "204"])
        self.assertEqual(self.report, e.evidence())

    def test_remote_status_ownership_and_set(self):
        e.check_ledger(self.rows, self.expected)
        for change in [{"owner": 18}, {"disposition": "unlisted-only"}, {"authority": "other"},
                       {"path": "/different"}, {"responses": ["2XX"]}, {"required_modes": []}]:
            with self.subTest(change=change), self.assertRaises(InventoryError):
                e.check_ledger([self.rows[0] | change, *self.rows[1:]], self.expected)
        for rows in [self.rows[1:], self.rows + self.rows[:1]]:
            with self.assertRaises(InventoryError):
                e.check_ledger(rows, self.expected)

    def test_comparison_distinguishes_generated_and_catalog_only(self):
        report = e.load_json(e.read(e.SDK / "routes.json"))
        row = next(r for r in report["catalog_only"] if r["operation_id"] == "GetServerUserData")
        report["catalog_only"].remove(row)
        with self.assertRaisesRegex(InventoryError, "missing Go"):
            e.check_comparison(report, self.expected)
        report["files"]["api/instance/v1/instance_sdk.go"]["routes"].append(
            {"scope": "catalog-supported", "catalog": row}
        )
        with self.assertRaisesRegex(InventoryError, "Go comparison changed"):
            e.check_comparison(report, self.expected)
        report["files"][e.GUEST]["count"] = 5
        with self.assertRaisesRegex(InventoryError, "guest coverage"):
            e.check_comparison(report, self.expected)

    def test_new_bindings_require_a_decision(self):
        for path in ["/conf?format=json", "/user_data/{key}", "/user_data?format=json", "/scim/Users"]:
            row = self.rows[0] | {"path": path, "id": "extra/v1/Api/Unexpected"}
            with self.subTest(path=path), self.assertRaisesRegex(InventoryError, "additional"):
                e.check_ledger([*self.rows, row], self.expected)

    def test_scim_handoff_change_needs_review(self):
        catalog = e.load_json(e.read(e.DIRECTORY / "inventory.json"))
        url = "https://www.scaleway.com/en/developers/api/iam/v1alpha1/schema.yml"
        schema = e.parse_schema(e.archived(e.Sources(e.DIRECTORY), catalog["sources"], url, e.SCHEMAS[e.IAM]))
        changed = deepcopy(schema)
        changed["components"]["schemas"]["scaleway.iam.v1alpha1.Scim"]["properties"]["base_url"] = {
            "type": "string"
        }
        with self.assertRaisesRegex(InventoryError, "handoff"):
            e.remote_rows(e.IAM, changed)
        schema["paths"].pop("/iam/v1alpha1/scim/{scim_id}")
        with self.assertRaisesRegex(InventoryError, "management set"):
            e.remote_rows(e.IAM, schema)


if __name__ == "__main__":
    unittest.main()
