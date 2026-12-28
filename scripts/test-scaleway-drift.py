#!/usr/bin/env python3
"""Check all planes and preserve the strongest failure without using public services."""

import hashlib
import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

import check_scaleway_drift as command
import scaleway_protocol_drift as drift
from provider_drift_model import canonical_bytes
from scaleway_protocol_drift import DOC_REV, PAGES, REF, REPO, latest, page_changes, pages
from scaleway_protocol_sources import PROVIDER
from scaleway_source_fetch import InventoryError, approved_url, fetch

INDEX = "https://www.scaleway.com/en/developers/api"


class PublicDocument(unittest.TestCase):
    def run_curl(self, response, version=b"curl 8.4.0 (linux)"):
        with patch("scaleway_source_fetch.subprocess.run") as run:
            run.side_effect = [subprocess.CompletedProcess([], 0, stdout=data)
                               for data in (version, response)]
            data = fetch(INDEX, 5, timeout=1)
            args, kw = run.call_args
            self.assertEqual(args[0][:2], ["curl", "-q"])
            self.assertEqual(args[0][-2:], ["--url", INDEX])
            self.assertNotIn("--location", args[0])
            self.assertIn("--noproxy", args[0])
            self.assertEqual(args[0][args[0].index("--max-filesize") + 1], "5")
            self.assertEqual(set(kw["env"]), {"LC_ALL", "PATH"})
            self.assertLessEqual(kw["timeout"], 1)
            return data

    def test_exact_limit_and_trailing_newline(self):
        self.assertEqual(self.run_curl(b"ABCD\n\n200:identity"), b"ABCD\n")
        self.assertEqual(self.run_curl(b"12345\n200:"), b"12345")

    def test_status_encoding_and_length(self):
        for value in (b"abc", b"\n200:", b"123456\n200:", b"a\n302:", b"a\n403:",
                      b"a\n206:", b"a\n200:gzip"):
            with self.assertRaises(InventoryError):
                self.run_curl(value)

    def test_old_curl_and_failed_transfer(self):
        with self.assertRaises(InventoryError):
            self.run_curl(b"ok\n200:", b"curl 8.3.0 (linux)")
        with patch("scaleway_source_fetch.subprocess.run", side_effect=subprocess.CalledProcessError(18, [])):
            with self.assertRaises(InventoryError):
                fetch(INDEX)


class ProtocolDrift(unittest.TestCase):
    def test_existing_read_only_workflow_checks_sources_without_capture(self):
        root = Path(__file__).resolve().parents[1]
        workflow = (root / ".github/workflows/hetzner-api-drift.yml").read_text(encoding="utf-8")
        self.assertIn("permissions:\n  contents: read", workflow)
        self.assertIn("  compare-scaleway:\n", workflow)
        self.assertIn("          cargo fetch --locked --manifest-path tools/prepared-coverage-check/Cargo.toml\n"
                      "          python3 scripts/check_scaleway_drift.py --fetch\n", workflow)
        for forbidden in ("--capture", "--write", "secrets.", "scaleway_live"):
            self.assertNotIn(forbidden, workflow)

    def test_only_fixed_repo_and_revision(self):
        approved_url(REF)
        approved_url(f"{REPO}/git/trees/{DOC_REV}?recursive=1")
        url = PROVIDER["sqs"].replace(DOC_REV, "0" * 40)
        approved_url(url)
        for rejected in (url + "/other", url.replace("0" * 40, "main"), url.replace("queues-support", "new"),
                         REF + "?token=bad", REF.replace("main", "next"),
                         f"{REPO}/git/trees/{DOC_REV}?recursive=2"):
            with self.assertRaises(InventoryError):
                approved_url(rejected)

    def test_main_ref_only(self):
        ref = dict(ref="refs/heads/main", object=dict(sha=DOC_REV, type="commit"))
        self.assertEqual(latest(json.dumps(ref).encode()), DOC_REV)
        for wrong in ("trunk", "../main", "A" * 40):
            ref["object"]["sha"] = wrong
            with self.assertRaises(InventoryError):
                latest(json.dumps(ref).encode())

    def test_incomplete_or_duplicate_tree(self):
        row = dict(path="pages/example.mdx", sha=DOC_REV, type="blob", mode="100644")
        tree = dict(sha=DOC_REV, truncated=False, tree=[row])
        self.assertEqual(pages(lambda _: json.dumps(tree).encode(), DOC_REV), {"pages/example.mdx": DOC_REV})
        for change in ({"truncated": True}, {"tree": []}, {"tree": [row, row]}, {"sha": "1" * 40}):
            with self.assertRaises(InventoryError):
                pages(lambda _: json.dumps(tree | change).encode(), DOC_REV)

    def test_reviewed_tree_must_match_the_independent_digest(self):
        baseline = dict.fromkeys(PAGES, DOC_REV)
        digest = hashlib.sha256(canonical_bytes(baseline)).hexdigest()
        with patch.object(drift, "TREE_SHA256", digest), patch.object(drift, "pages") as request:
            request.return_value = baseline
            self.assertEqual(drift.reviewed_pages(None), baseline)
            request.assert_called_once_with(None, drift.TREE_REV)
            for other in ({"pages/new.mdx": DOC_REV},
                          baseline | {"pages/new.mdx": DOC_REV},
                          baseline | {next(iter(PAGES)): "a" * 40}):
                request.return_value = other
                with self.assertRaisesRegex(ValueError, "baseline documentation tree"):
                    drift.reviewed_pages(None)

    def test_prose_can_change_without_api_keywords_in_its_path(self):
        path = "pages/vpc/troubleshooting/private-dns-dhcp-not-working.mdx"
        docs = dict.fromkeys(PAGES, DOC_REV) | {path: DOC_REV}
        self.assertEqual(page_changes(docs, docs | {path: "a" * 40}),
                         [f"changed document: {path!r}"])
        md = "pages/next/guide.md"
        row = dict(path=md, sha=DOC_REV, type="blob", mode="100644")
        tree = dict(sha=DOC_REV, truncated=False, tree=[row])
        self.assertEqual(pages(lambda _: json.dumps(tree).encode(), DOC_REV), {md: DOC_REV})

    def test_doc_add_remove_edit_and_unrelated_build(self):
        docs = dict.fromkeys(PAGES, DOC_REV)
        changed = docs.copy()
        changed["pages/new.mdx"] = DOC_REV
        self.assertEqual(len(page_changes(docs, changed)), 1)
        self.assertEqual(page_changes(docs, docs), [])
        changed.pop(next(iter(PAGES)))
        self.assertEqual(len(page_changes(docs, changed)), 2)
        changed[next(iter(changed))] = "1" * 40
        self.assertEqual(len(page_changes(docs, changed)), 3)


class Combined(unittest.TestCase):
    def setUp(self):
        self.pins = self.enterContext(patch.object(command.codec_pins, "verify"))
        self.codec_live = self.enterContext(patch.object(command.codec_pins, "live", return_value=0))
        self.coverage = self.enterContext(patch.object(command.coverage, "verify", return_value={"example": {}}))
        self.control = self.enterContext(patch.object(command.control, "main", return_value=0))
        self.protocols = self.enterContext(patch.object(command.protocols, "check", return_value=0))
        self.clients = self.enterContext(patch.object(command.clients, "live", return_value=0))

    def test_customer_sdk_changes_and_incomplete_observation(self):
        self.clients.return_value = 1
        self.assertEqual(command.main(["--fetch"]), 1)
        self.clients.side_effect = InventoryError()
        self.assertEqual(command.main(["--fetch"]), 2)

    def test_offline_by_default(self):
        self.assertEqual(command.main([]), 0)
        self.pins.assert_called_once_with()
        self.codec_live.assert_not_called()
        self.control.assert_called_once_with([])
        self.protocols.assert_not_called()

    def test_bad_codec_baseline_prevents_live_observation(self):
        self.pins.side_effect = InventoryError("bad codec pin")
        self.assertEqual(command.main(["--fetch"]), 2)
        self.control.assert_not_called()
        self.protocols.assert_not_called()
        self.codec_live.assert_not_called()
        self.clients.assert_not_called()

    def test_codec_review_or_incomplete_preserves_strongest_failure(self):
        self.codec_live.return_value = 1
        self.assertEqual(command.main(["--fetch"]), 1)
        self.control.return_value = 2
        self.assertEqual(command.main(["--fetch"]), 2)
        self.control.return_value = 1
        self.codec_live.side_effect = InventoryError("incomplete")
        self.assertEqual(command.main(["--fetch"]), 2)

    def test_failed_first_plane_cannot_be_hidden(self):
        self.control.return_value = 2
        self.assertEqual(command.main(["--fetch"]), 2)
        self.protocols.assert_called_once_with()

    def test_review_and_incomplete(self):
        self.control.return_value = 1
        self.assertEqual(command.main(["--fetch"]), 1)
        self.protocols.return_value = 2
        self.assertEqual(command.main(["--fetch"]), 2)

    def test_release_checks_execution(self):
        self.coverage.side_effect = [{}, InventoryError("no execution coverage")]
        self.assertEqual(command.main(["--release"]), 1)
        self.coverage.assert_called_with(complete=True)
        self.control.assert_called_once_with(["--fetch"])
        self.protocols.assert_called_once_with()
        self.codec_live.assert_called_once_with()

    def test_invalid_baseline_stops_first(self):
        self.coverage.side_effect = InventoryError("incomplete ledger")
        self.assertEqual(command.main(["--fetch"]), 2)
        self.control.assert_not_called()
        self.protocols.assert_not_called()


if __name__ == "__main__":
    unittest.main()
