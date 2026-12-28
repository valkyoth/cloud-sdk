#!/usr/bin/env python3
"""Contract identity, reachable shape, assignment, and implementation evidence regressions."""

from copy import deepcopy
from decimal import Decimal
import unittest

from check_scaleway_coverage import MODES, protocols, subscription_support, summarize, verify, verify_links
from scaleway_field_graph import fingerprint, operation_graph
from scaleway_ownership import owner
from scaleway_pagination import profile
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

    def test_pagination_requires_exact_progress_evidence(self):
        row = dict(method="GET", path="/things/{id}", operation_id="GetThing")
        query = self.operation["parameters"]
        query.extend({"name": name, "in": "query", "schema": {"type": "integer"}}
                     for name in ("page", "page_size"))
        with self.assertRaises(InventoryError):
            profile(self.schema, row, ai=False)
        self.properties["total_count"] = {"type": "integer"}
        self.assertEqual(profile(self.schema, row, ai=False),
                         dict(rate="RetryAfterOnly", style="PageSize", maximum=100,
                              total="Body", field="list", kind="Array"))
        for field in ("next_page_token", "has_more", "last_id", "second_list"):
            self.properties[field] = {"type": "array" if field == "second_list" else "string"}
            with self.assertRaises(InventoryError):
                profile(self.schema, row, ai=False)
            del self.properties[field]
        query.append({"name": "cursor", "in": "query"})
        with self.assertRaises(InventoryError):
            profile(self.schema, row, ai=False)

    def test_sns_subscription_exclusion_requires_all_five_unsupported(self):
        sns = protocols.verify()["products"]["sns"]
        row, = [v for v in sns["actions"] if v["name"] == "SetSubscriptionAttributes"]
        self.assertEqual(subscription_support(sns, row), ("no-supported-input", None))
        for key in sns["attributes"]["Subscription attributes"]:
            for value in ("P", "Y", "", None):
                copy = deepcopy(sns)
                table = copy["attributes"]["Subscription attributes"]
                if value is None:
                    del table[key]
                else:
                    table[key]["support"] = value
                with self.assertRaises(InventoryError):
                    subscription_support(copy, row)
        copy = deepcopy(sns)
        copy["attributes"]["Subscription attributes"]["Additional"] = {"support": "N"}
        with self.assertRaises(InventoryError):
            subscription_support(copy, row)
        for field in ("P", "Y", "N"):
            candidate = deepcopy(row)
            candidate["request"]["AttributeName"]["support"] = field
            if field == "P":
                candidate["owner"] = None
            with self.assertRaises(InventoryError):
                subscription_support(sns, candidate)

    def test_cockpit_group_intersection(self):
        from check_scaleway_coverage import UNMATCHED, cockpit_contracts
        product = protocols.verify()["products"]["cockpit"]
        source = list(cockpit_contracts(product))
        self.assertEqual(len(source), 84)
        self.assertEqual(len(UNMATCHED), 19)
        for i, (contract, _) in enumerate(source):
            if contract["id"] in UNMATCHED:
                self.assertIsNone(contract["owner"])
                self.assertEqual(contract["disposition"], "no-upstream-route")
                for field, value in [("owner", 66), ("path", "/changed"), ("method", "PATCH")]:
                    drift = deepcopy(product)
                    drift["endpoints"][i][field] = value
                    with self.assertRaises(InventoryError):
                        list(cockpit_contracts(drift))
        reviewed = {row["id"]: row["owner"] for row, _ in source}
        self.assertEqual(reviewed["cockpit/metrics/POST/prometheus/api/v1/read"], 65)
        self.assertEqual(reviewed["cockpit/logs/GET/loki/api/v1/tail"], 65)
        self.assertIsNone(reviewed["cockpit/logs/POST/loki/api/v1/tail"])
        self.assertIsNone(reviewed["cockpit/metrics/GET/prometheus/api/v1/read"])

    def test_native_telemetry_is_not_a_second_http_export(self):
        from check_scaleway_coverage import GRPC_EXPORT, cockpit_contracts
        product = protocols.verify()["products"]["cockpit"]
        records = {row["id"]: row for row, _ in cockpit_contracts(product)}
        self.assertEqual(records[GRPC_EXPORT]["disposition"], "native-grpc")
        self.assertIsNone(records[GRPC_EXPORT]["owner"])
        self.assertEqual(sum(r["owner"] == 66 for r in records.values()), 7)
        for field, value in [("owner", 65), ("path", "/elsewhere"), ("method", "GET")]:
            drift = deepcopy(product)
            row, = [r for r in drift["endpoints"] if r["path"].endswith("TraceService/Export")]
            row[field] = value
            with self.assertRaises(InventoryError):
                list(cockpit_contracts(drift))

    def test_real_owners_and_denominator(self):
        entries = verify()
        excluded = [r for r in entries.values() if r["disposition"] == "no-supported-input"]
        self.assertEqual([r["id"] for r in excluded], ["sns/2010-03-31/SetSubscriptionAttributes"])
        self.assertIsNone(excluded[0]["owner"])
        self.assertEqual(excluded[0]["required_modes"], [])
        pages = [r["progress"] for r in entries.values() if "style" in r.get("progress", {})]
        self.assertEqual(len(pages), 327)
        self.assertEqual(sum(p["style"] == "PageToken" for p in pages), 24)
        self.assertEqual(sum(p["kind"] == "Map" for p in pages), 3)
        self.assertEqual(sum(p["maximum"] == 1000 for p in pages), 5)
        self.assertEqual(sum(p["total"] == "Header" for p in pages), 11)
        self.assertEqual(sum(p["kind"] == "File" for p in pages), 1)
        owners = {r["owner"] for r in entries.values() if r["owner"]}
        self.assertEqual(owners, set(range(14, 75)) - {23})  # 23 is a shared boundary, not a second S3 client.
        self.assertEqual(sum(r["disposition"] == "unlisted-only" for r in entries.values()), 74)
        self.assertFalse(any(r["disposition"] == "unresolved" for r in entries.values()))
        self.assertEqual(sum(r["id"].startswith("artifactregistry/") for r in entries.values()), 18)
        extra = [r for r in entries.values() if r.get("stability") == "experimental"]
        self.assertEqual(len(extra), 142)
        self.assertTrue(all(r["owner"] and r["auth"] == "X-Auth-Token" for r in extra))
        for family, count in [("vps/", 12), ("dataviz/", 19), ("billing/v2/", 16)]:
            self.assertEqual(sum(r["id"].startswith(family) for r in extra), count)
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
        reviewed = [r for r in entries.values() if "effect" in r]
        self.assertEqual(len(reviewed), 1605)
        for r in reviewed:
            self.assertEqual(r["effect"]["retry"], "Never")
            if r["id"].endswith("/sse"):
                self.assertEqual(r["effect"], entries[r["id"].removesuffix("/sse")]["effect"])


if __name__ == "__main__":
    unittest.main()
