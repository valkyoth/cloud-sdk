#!/usr/bin/env python3
"""Prove the exact December scope and cross-SDK discrepancies, without network."""
from copy import deepcopy
import json
import unittest
from unittest.mock import patch

from check_scaleway_inventory import LOCK, build_parser, unresolved
import scaleway_clients as clients
from scaleway_inventory import load_json
from scaleway_scope import MOVE, PANEL, VPC, classify, reviewed
from scaleway_sdk_surface import SDK, key
from scaleway_source_fetch import InventoryError, approved_url


class Sources(unittest.TestCase):
    def test_pins_before_tar(self):
        for name, (rev, _) in clients.PINS.items():
            url = f"https://codeload.github.com/scaleway/scaleway-sdk-{name}/tar.gz/{rev}"
            approved_url(url)
            for changed in [url + "?a=1", url + "/extra", url.replace(rev, "latest")]:
                with self.assertRaises(InventoryError):
                    approved_url(changed)
            with patch.object(clients.tarfile, "open") as run, self.assertRaises(InventoryError):
                clients.select(name, b"wrong bytes")
            run.assert_not_called()

    def test_source_names_and_digest(self):
        with self.assertRaises(KeyError):
            clients.read_source("../example")
        path = "scaleway-async/scaleway_async/billing/v2/api.py"
        self.assertIn("/billing/v2/", clients.read_source(path))
        entries = deepcopy(clients._index())
        original = entries[path]
        for field, value in [("sha256", "../example"), ("size_bytes", 0)]:
            with patch.object(clients, "_index", return_value=entries), self.assertRaises(InventoryError):
                entries[path] = original | {field: value}
                clients.read_source(path)

    def test_unknown_templates(self):
        js = "method: 'GET',\npath: `/vpc/v2/regions/\u0024{valid}/vpcs`,"
        py = 'self._request("GET", f"/vpc/v2/regions/{region}/vpcs",'
        for raw, lang in [(js, "js"), (py, "python")]:
            self.assertEqual(clients.routes(raw, lang), {("GET", "/vpc/v2/regions/{}/vpcs")})
            for bad in [raw + raw, raw.replace("GET", "TRACE"), raw.replace("/vpc/", "/../"),
                        raw.replace("/vpc/", "/%2F/"), raw.replace("GET", "get")]:
                with self.assertRaises(InventoryError):
                    clients.routes(bad, lang)

    def test_changed_branch(self):
        def simulate(sha):
            return json.dumps({"ref": "refs/heads/main", "object": {"type": "commit", "sha": sha}}).encode()
        with patch.object(clients, "fetch", return_value=simulate("0" * 40)):
            self.assertEqual(clients.live(), 1)
        with patch.object(clients, "fetch", return_value=simulate("not a commit")), self.assertRaises(InventoryError):
            clients.live()


class Scope(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        build_parser()
        cls.control = load_json(LOCK.read_bytes())
        cls.report = load_json((SDK / "routes.json").read_bytes())
        cls.routes = clients.read_routes()

    def test_exact_inventory_retains_raw_discrepancies(self):
        effective, supplements = reviewed(self.control)
        self.assertEqual(len(unresolved(self.control)), 17)
        self.assertEqual(unresolved(effective), [])
        self.assertEqual(supplements[0][0]["family"], "artifactregistry")
        self.assertEqual(len(supplements[0][0]["operations"]), 18)
        included = {key(op) for e in effective["entries"] if e.get("experimental") for op in e["operations"]}
        self.assertEqual(included, {PANEL, VPC})
        unlisted = [op for e in effective["entries"] if e["disposition"] == "unlisted-only"
                    for op in e["operations"]]
        self.assertEqual(len(unlisted), 74)
        notify, = [op for op in unlisted if op["operation_id"] == "NotifyAccount"]
        self.assertTrue(notify["deprecated"])
        self.assertIn("GetOrganization", {op["operation_id"] for op in unlisted})
        self.assertTrue(all(key(op) not in self.routes["python"] | self.routes["js"] for op in unlisted))

    def test_cannot_inherit_review(self):
        for altered in [{"observed_at": "later"}, {"sdk_only_candidates": []},
                        {"entries": self.control["entries"][:-1]}]:
            with self.assertRaises(InventoryError):
                reviewed(self.control | altered)

    def test_independent_sdk_disagreement(self):
        old_move = ("POST", "/lb/v1/zones/{}/lbs/{}/move-ipam")
        self.assertIn(MOVE, self.routes["js"])
        self.assertNotIn(old_move, self.routes["js"])
        reverted = deepcopy(self.routes)
        reverted["js"].remove(MOVE)
        reverted["js"].add(old_move)
        with self.assertRaises(InventoryError):
            classify(self.control, self.report, reverted)
        for client, route in [("python", PANEL), ("python", VPC), ("js", old_move),
                              ("js", MOVE), ("js", ("DELETE", "/new"))]:
            changed = deepcopy(self.routes)
            changed[client].symmetric_difference_update({route})
            with self.assertRaises(InventoryError):
                classify(self.control, self.report, changed)

    def test_operation_rename_cannot_broaden_eligibility(self):
        report = deepcopy(self.report)
        row, = [op for f in report["files"].values() for op in f["routes"] if key(op) == PANEL]
        row["operation_id"] = "CreateControlPanel"
        with self.assertRaises(InventoryError):
            classify(self.control, report, self.routes)


if __name__ == "__main__":
    unittest.main()
