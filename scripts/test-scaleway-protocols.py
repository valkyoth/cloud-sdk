#!/usr/bin/env python3
"""Offline compatibility inventory regression tests; never contact data-plane services."""

import copy
from io import BytesIO
from pathlib import Path
import tempfile
import unittest

from check_scaleway_inventory import Sources, LOCK
from check_scaleway_protocols import PROTOCOLS, FILENAME, observe, projection, verify
from scaleway_compatibility import aws_model, cockpit_rows, messaging_rows, registry_rows, s3_rows
from scaleway_inventory import load_json
from scaleway_protocol_sources import URLS
from scaleway_source_fetch import InventoryError, approved_url, read_bounded


class Protocols(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.lock = verify()
        cls.control = load_json(LOCK.read_bytes())
        cls.records = cls.lock["sources"]
        archive = Sources(PROTOCOLS)
        cls.raw = {key: archive.get(url, record) for (key, url), record in
                   zip(URLS.items(), cls.records, strict=True)}

    def test_denominator(self):
        products = self.lock["products"]
        self.assertEqual(len([r for r in products["s3"]["actions"] if r["owner"]]), 57)
        for key in ("sqs", "sns"):
            self.assertEqual(len(products[key]["actions"]), 14)
        self.assertEqual(len(products["cockpit"]["endpoints"]), 84)
        self.assertEqual(len(products["generative"]["operations"]), 11)

    def test_missing_source_and_order(self):
        for records in [self.records[:-1], list(reversed(self.records)), self.records * 2]:
            with self.assertRaises(InventoryError):
                observe(Sources(PROTOCOLS), records)

    def test_wrong_digest_size(self):
        for bad in [{"size_bytes": 1}, {"sha256": "f" * 64}, {"sha256": "../escape"}]:
            with self.assertRaises((InventoryError, OSError)):
                observe(Sources(PROTOCOLS), [self.records[0] | bad, *self.records[1:]])

    def test_truncated_body(self):
        response = BytesIO(b"short")
        response.headers = {"Content-Length": "10"}
        with self.assertRaisesRegex(InventoryError, "incomplete"):
            read_bounded(response, 100)

    def test_pins_are_not_url_prefixes(self):
        for url in URLS.values():
            approved_url(url)
            for bad in (url + "/extra", url + "?x", url + "#x", url.replace("https:", "http:")):
                with self.assertRaises(InventoryError):
                    approved_url(bad)

    def test_capture_is_non_overwriting(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(InventoryError):
                verify(Path(root), capture=True)

    def test_missing_model_action(self):
        model = aws_model("s3", self.raw["aws-s3"])
        del model["operations"]["ListBuckets"]
        with self.assertRaises(InventoryError):
            s3_rows(self.raw["s3"].decode(), model)

    def test_reject_unsupported_aws_parameters(self):
        products = self.lock["products"]
        receive = next(a for a in products["sqs"]["actions"] if a["name"] == "ReceiveMessage")
        self.assertEqual(receive["request"]["VisibilityTimeout"]["support"], "N")
        self.assertEqual(receive["request"]["AttributeName.N (array)"]["support"], "P")
        self.assertEqual(receive["request"]["QueueUrl"]["support"], "Y")
        self.assertNotIn("AddPermission", {a["name"] for a in products["sqs"]["actions"]})
        self.assertEqual(products["sns"]["attributes"]["Topic attributes"]["SignatureVersion"]["support"], "N")

    def test_flag_permissions_and_group_binding(self):
        for service in ("sqs", "sns"):
            text = self.raw[service].decode()
            model = aws_model(service, self.raw["aws-" + service])
            for bad in (text.replace("**Y**", "**X**"), text.replace("CanManage", "CanOther"),
                        text.replace(" Request\n", " Result\n"), text + "\n" + text):
                with self.assertRaises(InventoryError):
                    messaging_rows(service, bad, model)

    def test_cockpit_methods_authority_and_path(self):
        body = self.raw["cockpit"].decode()
        for bad in (body.replace("`POST`", "`PUT`"), body.replace("scw.cloud", "elsewhere.example"),
                    body.replace("/api/v1/push", "/../admin"), body + "\n" + body):
            with self.assertRaises(InventoryError):
                cockpit_rows(bad)

    def test_unconfirmed_distribution_routes(self):
        rows = registry_rows(self.raw["oci"].decode())
        self.assertEqual({row["standard"] for row in rows if row["owner"]},
                         {"1", "2", "3", "4a", "5", "6", "7"})
        with self.assertRaises(InventoryError):
            registry_rows(self.raw["oci"].decode().replace("end-7", "end-unexpected"))

    def test_ai_prose_conflict(self):
        control = copy.deepcopy(self.control)
        row = next(r for r in control["entries"] if r["route"] == "/api/generative-apis")
        row["operations"].append(dict(method="POST", path="/v1/completions", operation_id="Legacy"))
        with self.assertRaisesRegex(InventoryError, "contradicts"):
            projection(self.raw, control)

    def test_missing_support_rows_change_projection(self):
        truncated = self.raw | {"s3": b"\n".join(
            line for line in self.raw["s3"].splitlines() if b"GetBucketAcl" not in line)}
        self.assertNotEqual(projection(truncated, self.control), self.lock["products"])
        self.assertTrue((PROTOCOLS / FILENAME).is_file())


if __name__ == "__main__":
    unittest.main()
