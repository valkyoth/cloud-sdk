#!/usr/bin/env python3
"""The public service guide must not report stale scope as current."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import check_scaleway_services as services


class ServiceIndex(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = services.read()
        cls.one = next(row for row in cls.rows if row["owner"] == 14)

    def test_inventory(self):
        tables = services.table(self.rows)
        self.assertIn("| 1591 | 142 | 46 |", tables)
        self.assertIn("| **Data-plane total** | | 171 |", tables)
        self.assertIn("`remote-read` | 1 |", tables)
        self.assertIn("`generative` | 3 |", tables)
        self.assertIn("`serverless_jobs::v1alpha2`", tables)
        self.assertIn("[Clusters for Apache Spark (Data Lab)](SCALEWAY_ANALYTICS.md) | `datalab::", tables)
        self.assertIn("[Generative APIs - Dedicated Deployment (Dedicated Inference)]"
                      "(SCALEWAY_INFERENCE.md) | `inference::", tables)
        self.assertIn("`vps::v1` | 12 | 12 |", tables)

    def test_admission(self):
        for change in (
                {"required_modes": ["blocking"]},
                {"owner": None},
                {"stability": "experimental"},
                {"deprecated": True},
                {"id": "untitled/v2/Api/Lookup"},
                {"id": "account/v3/Api/NewTransaction", "owner": 29},
                {"authority": "unsupported"}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                services.table([r | change if r is self.one else r for r in self.rows])
        with self.assertRaises(ValueError):
            services.table(self.rows + [self.one])

    def test_table_cannot_claim_extra_rows_or_lose_the_deprecation_column(self):
        page = services.INDEX.read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as work:
            index = Path(work) / "index.md"
            with patch.object(services, "INDEX", index):
                for broken in (page.replace("| Deprecated |", "| Active |"),
                               page + "\n| other service | 1 |\n",
                               page.replace("<!-- end services -->", ""),
                               page + page,
                               page.replace("`remote-read` | 1 |", "`remote-read` | 2 |")):
                    index.write_text(broken, encoding="utf-8")
                    with self.assertRaises(ValueError):
                        services.main()


if __name__ == "__main__":
    unittest.main()
