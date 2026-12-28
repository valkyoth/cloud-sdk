#!/usr/bin/env python3
"""Contract identity, reachable shape, assignment, and implementation evidence regressions."""

from copy import deepcopy
from decimal import Decimal
import unittest

from check_scaleway_coverage import MODES, summarize, verify, verify_links
from scaleway_field_graph import fingerprint, operation_graph
from scaleway_ownership import owner
from scaleway_source_fetch import InventoryError


def example():
    return {
        "openapi": "3.1.0", "servers": [{"url": "https://api.scaleway.com"}],
        "paths": {"/things/{id}": {"get": {
            "operationId": "GetThing", "security": [{"scaleway": []}],
            "parameters": [{"in": "path", "name": "id", "schema": {"type": "string"}}],
            "responses": {"200": {"content": {"application/json": {
                "schema": {"$ref": "#/components/schemas/Thing"}}}}},
        }}},
        "components": {"schemas": {"Thing": {"type": "object", "properties": {
            "tag": {"type": "string", "enum": ["a", "b"]},
            "list": {"type": "array", "items": {"oneOf": [
                {"type": "null"}, {"$ref": "#/components/schemas/Thing"}
            ]}},
        }}}},
    }


def graph(schema):
    return operation_graph(schema, next(iter(schema["paths"])), "GET")


class Coverage(unittest.TestCase):
    def setUp(self):
        self.schema = example()
        self.expected = fingerprint(graph(self.schema))
        self.properties = self.schema["components"]["schemas"]["Thing"]["properties"]
        self.operation = self.schema["paths"]["/things/{id}"]["get"]

    def changed(self):
        self.assertNotEqual(self.expected, fingerprint(graph(self.schema)))

    def test_nested_optional(self):
        self.properties["list"]["items"]["oneOf"].append({"type": "string", "nullable": True})
        self.changed()

    def test_enum_loss(self):
        self.properties["tag"]["enum"].pop()
        self.changed()

    def test_path_rename(self):
        self.schema["paths"]["/other/{id}"] = self.schema["paths"].pop("/things/{id}")
        self.changed()

    def test_missing_path_binding(self):
        self.operation["parameters"].clear()
        with self.assertRaises(InventoryError):
            graph(self.schema)

    def test_extra_status(self):
        self.operation["responses"]["404"] = {"description": "Absent"}
        self.changed()

    def test_changed_media(self):
        media = self.operation["responses"]["200"]["content"]
        media["application/octet-stream"] = media.pop("application/json")
        self.changed()

    def test_header_identity(self):
        self.operation["responses"]["200"]["headers"] = {"X-Test": {}, "x-test": {}}
        with self.assertRaises(InventoryError):
            graph(self.schema)

    def test_requiredness_and_decimal_bounds(self):
        self.properties["tag"]["minimum"] = Decimal("1.234567890123456789")
        self.changed()
        baseline = fingerprint(graph(self.schema))
        self.properties["tag"]["minimum"] += Decimal("0.000000000000000001")
        self.assertNotEqual(baseline, fingerprint(graph(self.schema)))
        baseline = fingerprint(graph(self.schema))
        self.operation["parameters"][0]["required"] = True
        self.assertNotEqual(baseline, fingerprint(graph(self.schema)))

    def test_recursive_reference_is_bounded(self):
        keys = [key for key in graph(self.schema) if key.endswith("/properties/tag")]
        self.assertEqual(keys, ["#/components/schemas/Thing/properties/tag"])

    def test_duplicate_entry(self):
        pair = ({"id": "test", "owner": 14, "disposition": "supported"}, graph(self.schema))
        with self.assertRaises(InventoryError):
            summarize([pair, pair])

    def test_nats_split(self):
        self.assertEqual(owner({"disposition": "supported", "family": "mnq", "interface": "NatsApi"},
                               {"method": "GET", "operation_id": "ListNatsCredentials",
                                "owner_candidates": [52, 54]}), 52)

    def test_execution_is_separate_from_disposition(self):
        key = "test"
        pair = ({"id": key, "owner": 14, "disposition": "supported"}, graph(self.schema))
        baseline = summarize([pair])
        evidence = {key: {"owner": 14, "modes": list(MODES), "contract_sha256": baseline[key]["contract_sha256"]}}
        verify_links(baseline, evidence, complete=True)
        for missing in MODES:
            links = deepcopy(evidence)
            links[key]["modes"].remove(missing)
            with self.assertRaises(InventoryError):
                verify_links(baseline, links, complete=False)
        with self.assertRaises(InventoryError):
            verify_links(baseline, {}, complete=True)
        with self.assertRaises(InventoryError):
            verify_links({}, evidence, complete=False)
        self.properties["other"] = {"type": "integer"}
        revised = summarize([(pair[0], graph(self.schema))])
        with self.assertRaises(InventoryError):
            verify_links(revised, evidence, complete=True)

    def test_real_owners_and_denominator(self):
        entries = verify()
        owners = {r["owner"] for r in entries.values() if r["owner"]}
        self.assertEqual(owners, set(range(14, 75)) - {23})  # 23 is a shared boundary, not a second S3 client.
        self.assertEqual(sum(r["disposition"] == "unlisted-only" for r in entries.values()), 74)
        self.assertFalse(any(r["disposition"] == "unresolved" for r in entries.values()))
        self.assertEqual(sum(r["id"].startswith("artifactregistry/") for r in entries.values()), 18)
        for operation, owner in [("ListControlPanels", 61), ("ListRoutesWithNexthop", 30)]:
            row, = [r for key, r in entries.items() if key.endswith("/" + operation)]
            self.assertEqual((row["stability"], row["owner"]), ("experimental", owner))
        self.assertEqual(entries["search/v1alpha1/Api/SearchResources"]["owner"], 14)
        self.assertEqual(entries["data_orchestrator/v1alpha2/Api/StartWorkflowDefinition"]["owner"], 53)
        limits = [r for r in entries.values() if r["id"].startswith("generative_apis/v1/Api/")]
        self.assertEqual(len(limits), 2)
        for row in limits:
            self.assertEqual((row["owner"], row["authority"], row["auth"]),
                             (71, "api.scaleway.com", "X-Auth-Token"))
        self.assertTrue(all(r["fields"] and r["contract_sha256"] for r in entries.values()))


if __name__ == "__main__":
    unittest.main()
