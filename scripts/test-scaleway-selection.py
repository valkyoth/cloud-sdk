#!/usr/bin/env python3
"""Exercise the 1.2.0 candidate and hypothetical public selection, without network I/O."""

from copy import deepcopy
import unittest
from unittest.mock import patch

import check_scaleway_selection as selection


class SelectionTests(unittest.TestCase):
    def setUp(self):
        self.plan = {
            "stage": "candidate", "version": "1.2.0", "baseline": "1.1.4", "anchor": False,
            "review_baseline": "1.1.4", "cumulative_milestones": ("1.2.0",),
            "crates": {
                name: {"version": "1.2.0", "previous_version": "1.1.4", "reason": "alignment",
                       "publish": False, "change": "metadata"} for name in selection.EXPECTED
            }
        }
        self.plan["crates"]["cloud-sdk-scaleway"].update(previous_version="none", change="code")
        self.packages = {name: {"name": name, "version": "1.2.0", "dependencies": []}
                         for name in selection.EXPECTED}
        self.packages["cloud-sdk-scaleway"]["dependencies"] = [
            {"name": name} for name in selection.EXPECTED[:4]
        ]
        self.enterContext(patch("release_train.semantic_tags_before", return_value=("1.1.4",)))
        self.changes = self.enterContext(patch("release_train.changed_packages",
                                                return_value=set(selection.EXPECTED)))

    def test_readmes_distinguish_candidate_and_public(self):
        draft = "| [Scaleway](url) | `1.2.0` review candidate | date |"
        ready = "| [Scaleway](url) | \u2705 Ready to use | date |"
        provider = "This crate is not yet published."
        selection.check_readmes("candidate", ready, ready, provider)
        selection.check_readmes("public", ready, ready, "Scaleway")
        for stage, root, core, text in (
            ("public", draft, draft, "Scaleway"), ("candidate", draft, draft, provider),
            ("candidate", "", "", provider), ("candidate", ready, draft, provider),
            ("candidate", ready + "\n" + ready, ready + "\n" + ready, provider),
            ("candidate", ready, ready, "Available"), ("public", ready, draft, "Scaleway"),
            ("candidate", ready, ready, provider + " Use the `scaleway` branch."),
            ("candidate", ready, ready, provider + " /blob/scaleway/docs/"),
            ("candidate", ready + "\n/tree/scaleway/", ready + "\n/tree/scaleway/", provider),
            ("public", ready, ready, provider), ("public", ready, ready, "After publication"),
            ("public", ready, ready, "/blob/scaleway/docs/"), ("public", ready, ready, "/tree/scaleway/"),
            ("public", ready + "\n" + ready, ready + "\n" + ready, "Scaleway"),
        ):
            with self.assertRaises(ValueError):
                selection.check_readmes(stage, root, core, text)

    def test_matrix_checks_current_order_versions_and_change_kinds(self):
        header = "| Package | Baseline | Candidate | Change |\n| --- | --- | --- | --- |\n"
        rows = [f"| `{name}` | `1.1.4` | `1.2.0` | `metadata` |" for name in selection.EXPECTED[:-1]]
        rows.append("| `cloud-sdk-scaleway` | none | `1.2.0` | `code` |")
        table = header + "\n".join(rows)
        history = "\n\n## History\n" + table
        selection.check_version_matrix(self.plan, table + history)
        for invalid in (
            table.replace("`metadata`", "`code`", 1),
            table.replace("1.2.0", "1.1.5", 1),
            table.replace("none", "`1.1.4`"),
            header + "\n".join(reversed(rows)),
            header + "\n".join(rows[1:]),
            table + "\n" + rows[0],
        ):
            with self.assertRaisesRegex(ValueError, "version matrix"):
                selection.check_version_matrix(self.plan, invalid + history)

    def test_preview_never_selects_in_place(self):
        for stage in ("candidate", "public"):
            self.plan["stage"] = stage
            for entry in self.plan["crates"].values():
                entry["publish"] = stage == "public"
            unchanged = deepcopy(self.plan)
            with patch.object(selection.release, "publish_sequence") as publish:
                self.assertEqual(selection.preview(self.plan, self.packages), selection.EXPECTED)
                publish.assert_not_called()
            self.assertEqual(unchanged, self.plan)

    def test_invalid_prior_version_or_selection(self):
        for field, value in (("publish", True), ("version", "1.1.4"),
                             ("previous_version", "1.1.4"), ("change", "metadata")):
            plan = deepcopy(self.plan)
            plan["crates"]["cloud-sdk-scaleway"][field] = value
            with self.assertRaises((ValueError, RuntimeError), msg=field):
                selection.preview(plan, self.packages)

    def test_order_and_workspace(self):
        with patch.object(selection.release, "PUBLISH_ORDER", selection.EXPECTED[::-1]):
            with self.assertRaises(ValueError):
                selection.preview(self.plan, self.packages)
        with self.assertRaises(RuntimeError):
            selection.preview(self.plan, dict(self.packages, unplanned={}))
        self.packages["cloud-sdk"]["dependencies"] = [{"name": "cloud-sdk-scaleway"}]
        with self.assertRaises(RuntimeError):
            selection.preview(self.plan, self.packages)

    def test_unchanged_package_rejected(self):
        self.changes.return_value.remove("cloud-sdk-hetzner")
        with self.assertRaisesRegex(RuntimeError, "tree did not change"):
            selection.preview(self.plan, self.packages)


if __name__ == "__main__":
    unittest.main()
