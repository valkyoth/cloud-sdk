#!/usr/bin/env python3
"""Offline mutation tests for the Scaleway route contract generator."""

import unittest

from check_scaleway_routes import AI, MNQ_PROTOCOLS, locations, resource_cases, routes
from scaleway_source_fetch import InventoryError


class RouteCases(unittest.TestCase):
    def setUp(self):
        self.path = "/generative-apis/v1/consumption-limits"
        self.entry = {
            "family": "generative_apis",
            "version": "v1",
            "route": "/api/generative-apis-consumption-limits",
            "operations": [{"method": "GET", "path": self.path, "operation_id": "GetLimits"}],
        }
        self.schema = {
            "info": {"version": "v1"},
            "servers": [{"url": "https://api.scaleway.com"}],
            "paths": {self.path: {"get": {"operationId": "GetLimits"}}},
        }

    def project(self):
        lines = []
        routes(self.entry, self.schema, {}, lines.append)
        return lines

    def test_family_does_not_determine_origin(self):
        self.assertEqual(self.project(), [f"control generative-apis v1 global {self.path}"])
        self.schema["servers"] = [{"url": "https://api.scaleway.ai"}]
        with self.assertRaises(InventoryError):
            self.project()
        self.entry["route"] = AI
        self.entry["operations"][0]["path"] = "/v1/models"
        self.schema["paths"] = {"/v1/models": self.schema["paths"][self.path]}
        self.assertEqual(self.project(), ["ai default /v1/models"])

    def test_path_and_operation_override_denied(self):
        item = self.schema["paths"][self.path]
        for target in [item, item["get"]]:
            target["servers"] = [{"url": "https://example.invalid"}]
            with self.assertRaises(InventoryError):
                self.project()
            del target["servers"]

    def test_missing_operation_denied(self):
        self.entry["operations"] = []
        with self.assertRaises(InventoryError):
            self.project()

    def test_only_reviewed_missing_enum_is_bounded(self):
        region = {"name": "region", "in": "path", "required": True, "schema": {}}
        body = {"parameters": [region]}
        path = "/data-orchestrator/v1alpha2/regions/{region}/workflow-runs"
        self.assertEqual(locations(MNQ_PROTOCOLS, {}, body), ["fr-par", "nl-ams"])
        for bad in [None, [], ["fr-par", "fr-par"], ["it-mil-3"], ["fr-par/other"]]:
            region["schema"]["enum"] = bad
            with self.subTest(bad=bad), self.assertRaises(InventoryError):
                locations(path, {}, body)
        region["schema"]["enum"] = ["fr-par"]
        self.assertEqual(locations(path, {}, body), ["fr-par"])
        with self.assertRaises(InventoryError):
            locations(path, body, body)

    def test_srn_prose_is_not_table_evidence(self):
        for index in [
            b"<code>srn://account.PARTITION/users/RESOURCE-ID</code>",
            b"<table><tr><th>Resource type</th><th>SRN</th></tr></table>",
            b"<table><tr><th>Resource type</th><th>SRN</th></tr><tr><td>Type</td></tr></table>",
        ]:
            with self.subTest(index=index), self.assertRaises(InventoryError):
                resource_cases(index)


if __name__ == "__main__":
    unittest.main()
