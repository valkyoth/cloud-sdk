#!/usr/bin/env python3
"""Offline C65a/C66 codec evidence, policy and observation regressions."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import urllib.request

import check_scaleway_codec_pins as check
import scaleway_codec_sources as lock
from scaleway_codec_sources import CODEC_URLS, INGESTION, REMOTE_READ
import scaleway_source_fetch as source
from scaleway_source_fetch import InventoryError


class Command(unittest.TestCase):
    def setUp(self):
        self.out = self.enterContext(redirect_stdout(StringIO()))
        self.err = self.enterContext(redirect_stderr(StringIO()))
        self.fetch = self.enterContext(patch.object(check, "fetch", side_effect=AssertionError("unexpected fetch")))


class Offline(Command):
    def test_exact_published_set_and_no_implicit_fetch(self):
        self.assertEqual(check.main([]), 0)
        self.fetch.assert_not_called()
        self.assertEqual((len(INGESTION), len(REMOTE_READ), len(CODEC_URLS)), (30, 3, 33))
        self.assertEqual(sum(pin.size_bytes for pin in INGESTION + REMOTE_READ), 299734)
        self.assertIn("offline", self.out.getvalue())
        with self.assertRaises(SystemExit):
            check.main(["--fet"])
        self.fetch.assert_not_called()

    def invalid_doc(self, name, changed):
        self.fetch.reset_mock()

        def read(path, label, maximum):
            if path.name == name:
                return changed
            return original(path, label, maximum)

        original = check.read_bounded_bytes
        with patch.object(check, "read_bounded_bytes", side_effect=read):
            self.assertEqual(check.main(["--fetch"]), 2)
        self.fetch.assert_not_called()

    def test_changed_missing_duplicated_malformed_and_unlisted_rows(self):
        for name, pins, _ in check.TABLES:
            text = (check.DOCS / name).read_text(encoding="utf-8")
            before, header, rows = text.partition(check.HEADER)
            first, second, *_ = rows.splitlines()
            pin = pins[0]
            novel = first.replace(pin.url, "https://untrusted.invalid/never-fetch")
            for operation, changed in {
                "stale hash": text.replace(pin.sha256, "0" * 64),
                "other valid digest": text.replace(pin.sha256, pins[1].sha256),
                "upper hex": text.replace(pin.sha256, pin.sha256.upper()),
                "bad digest": text.replace(pin.sha256, "g" * 64),
                "truncated": text.replace(pin.sha256, pin.sha256[:-1]),
                "missing": text.replace(first + "\n", ""),
                "duplicate": text.replace(second, first),
                "duplicate section": text + header + rows,
                "duplicate heading": text.replace("## Evidence pins", "## Evidence pins\n## Evidence pins"),
                "non-markdown separator": text.replace(first + "\n", first + "\u2028"),
                "label swap": text.replace(pin.label, pins[1].label),
                "row swap": before + header + rows.replace(first + "\n" + second, second + "\n" + first),
                "unlisted URL": text.replace(first, novel),
                "insertion": text + novel + "\n",
                "prefix insertion": novel + "\n" + text,
                "other admitted URL": text.replace(pin.url, pins[1].url),
                "query": text.replace(pin.url, pin.url + "?token=do-not-log"),
                "non-HTTPS": text.replace(pin.url, pin.url.replace("https:", "http:")),
                "malformed": text.replace(pin.url, "https://[broken"),
                "non-table line": text.replace(first, "X" * 2048),
                "malformed header": text.replace(header, "not a table\n"),
                "empty": "",
            }.items():
                with self.subTest(name=name, case=operation):
                    self.invalid_doc(name, changed.encode("utf-8"))
            self.invalid_doc(name, b"\xff")
        self.assertNotIn("do-not-log", self.err.getvalue())
        self.assertNotIn("untrusted.invalid", self.err.getvalue())

    def test_raw_source_markers_cannot_precede_the_evidence_table(self):
        for name, pins, _ in check.TABLES:
            text = (check.DOCS / name).read_text(encoding="utf-8")
            for marker in [
                pins[0].url,
                "[extra](https://RAW.GITHUBUSERCONTENT.COM/example)",
                "raw.githubusercontent.com",
                "raw.githubusercontent.com:443/example",
                "https://raw.githubusercontent.com.invalid/example",
                "https://example.invalid/?ref=raw.githubusercontent.com/example",
            ]:
                with self.subTest(name=name, marker=marker):
                    self.invalid_doc(name, (marker + "\n" + text).encode("utf-8"))

    def test_missing_oversized_and_linked_documents(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(check, "DOCS", Path(tmp)):
            self.assertEqual(check.main(["--fetch"]), 2)
            doc = Path(tmp) / check.TABLES[0][0]
            doc.symlink_to(Path(__file__).resolve())
            self.assertEqual(check.main(["--fetch"]), 2)
        with patch.object(check, "MAX_DOCUMENT", 1):
            self.assertEqual(check.main(["--fetch"]), 2)
        self.fetch.assert_not_called()

    def test_malformed_or_ambiguous_policy_is_not_a_source_of_urls(self):
        first, other = INGESTION[:2]
        for rejected in [
            first._replace(label=other.label),
            first._replace(url=other.url),
            first._replace(url=first.url + "/more"),
            first._replace(url=source.SDK_TREE),
            first._replace(url="https://other.invalid/nothing"),
            first._replace(size_bytes=True), first._replace(size_bytes=0),
            first._replace(size_bytes=check.MAX_FILE + 1),
            first._replace(sha256="0" * 63), first._replace(sha256="A" * 64),
        ]:
            table = (check.TABLES[0][0], (rejected, *INGESTION[1:]), 30)
            with self.subTest(pin=rejected.label), patch.object(check, "TABLES", (table, check.TABLES[1])):
                self.assertEqual(check.main(["--fetch"]), 2)
        self.fetch.assert_not_called()


class Observation(Command):
    def setUp(self):
        super().setUp()
        # Positive observations use tiny artificial byte strings, never cached documents.
        self.raw = b"example\n"
        self.pin = REMOTE_READ[0]._replace(
            size_bytes=len(self.raw), sha256=hashlib.sha256(self.raw).hexdigest())
        self.fetch.side_effect = None
        self.fetch.return_value = self.raw

    def test_hashes_include_all_raw_bytes_and_size(self):
        for value, expected in [(self.raw, 0), (b"example ", 1), (b"example", 1), (b"example\r\n", 1)]:
            self.fetch.return_value = value
            with self.subTest(value=value), patch.object(check, "TABLES", (("fixture", (self.pin,), 1),)):
                self.assertEqual(check.live(), expected)
        with patch.object(check, "TABLES", (("fixture", (self.pin._replace(size_bytes=1),), 1),)):
            self.fetch.return_value = self.raw
            self.assertEqual(check.live(), 1)
        self.assertIn(self.pin.label, self.out.getvalue())
        self.assertIn(self.pin.sha256, self.out.getvalue())
        self.assertNotIn("example", self.out.getvalue())

    def test_complete_comparison_observes_every_locked_address_once(self):
        self.assertEqual(check.main(["--fetch"]), 1)
        calls = self.fetch.call_args_list
        self.assertEqual([call.args[0] for call in calls], [pin.url for pin in INGESTION + REMOTE_READ])
        for call in calls:
            self.assertEqual(call.args[1], check.MAX_FILE)
            self.assertTrue(0 < call.kwargs["timeout"] <= check.PER_FILE)
        self.assertIn("33 changed", self.out.getvalue())

    def test_redirect_timeout_or_missing_data_cannot_be_a_drift_result(self):
        for failure in (InventoryError("redirect to an-untrusted-location"), TimeoutError(),
                        b"", b"x" * (check.MAX_FILE + 1)):
            self.fetch.side_effect = [self.raw, failure]
            with self.subTest(kind=type(failure)):
                self.assertEqual(check.main(["--fetch"]), 2)
        self.assertNotIn("an-untrusted-location", self.err.getvalue())
        self.assertNotIn("public files", self.out.getvalue())

    def test_aggregate_budget_and_elapsed_deadline(self):
        with patch.object(check, "MAX_TOTAL", 4):
            self.fetch.return_value = b"1234"
            with self.assertRaisesRegex(InventoryError, "aggregate"):
                check.live()
        self.assertEqual(self.fetch.call_args.args[1], 4)
        self.fetch.reset_mock()
        with patch.object(check.time, "monotonic", side_effect=[0, check.DEADLINE]):
            self.assertEqual(check.main(["--fetch"]), 2)
        self.fetch.assert_not_called()
        with patch.object(check.time, "monotonic", side_effect=[0, check.DEADLINE - 0.5, check.DEADLINE]):
            self.assertEqual(check.main(["--fetch"]), 2)
        self.assertEqual(self.fetch.call_args.kwargs["timeout"], 0.5)


class SourcePolicy(unittest.TestCase):
    def test_accidental_floating_revision_in_policy_cannot_open_an_origin(self):
        pin = REMOTE_READ[0].url
        for bad in [pin.replace("v3.5.0", "main"), pin.replace("v3.5.0", "latest"),
                    pin.replace("remote/", "../"), pin + "?", pin.replace(".com", ".com.invalid")]:
            with self.subTest(url=bad), patch.object(lock, "CODEC_URLS", frozenset({bad})):
                self.assertFalse(lock.admitted(bad))
                with self.assertRaises(InventoryError):
                    source.approved_url(bad)

    def test_only_exact_urls_are_added_to_the_worker(self):
        for url in CODEC_URLS:
            source.approved_url(url)
        real = REMOTE_READ[0].url
        with patch.object(source.subprocess, "run") as worker:
            for bad in [real + "?", real + "#section", real + "\n", real + "/other",
                        "https://example.invalid/" + real,
                        "https://example.invalid/?source=" + real,
                        real.replace(".com/", ".com@example.invalid/"),
                        real.replace("v3.5.0", "main"), real.replace("v3.5.0", "v3.5.1"),
                        real.replace("client.go", "client_test.go"), real.replace("client.go", "%63lient.go"),
                        real.replace("https:", "http:"), real.replace("://", "://test@"),
                        real.replace(".com/", ".com:443/"), real.replace(".com/", ".com.invalid/"),
                        real.replace("remote/", "remote/../remote/"),
                        INGESTION[0].url.replace("df311cdabe774a10d7d621c132aaf8df4dee892c", "a" * 40)]:
                with self.subTest(url=bad), self.assertRaises(InventoryError):
                    source.fetch(bad)
            worker.assert_not_called()

    def test_worker_does_not_inherit_config_or_credentials(self):
        with patch.object(source.subprocess, "run") as run:
            run.return_value.stdout = b"example"
            self.assertEqual(source.fetch(REMOTE_READ[0].url, 20, timeout=1), b"example")
            args, kw = run.call_args
            self.assertEqual(kw["env"], {"LC_ALL": "C", "PATH": os.defpath})
            self.assertEqual(json.loads(kw["input"]), [REMOTE_READ[0].url, 20])
            self.assertIn("-E", args[0])
            self.assertIn("-s", args[0])
            self.assertEqual(kw["timeout"], 1)
            self.assertEqual(kw["stderr"], subprocess.DEVNULL)

    def test_reject_redirects_changed_origin_and_compression(self):
        url = REMOTE_READ[0].url
        for code in (301, 302, 303, 307, 308):
            with self.subTest(code=code), self.assertRaises(InventoryError):
                source.NoRedirects().redirect_request(None, None, code, "redirect", {}, INGESTION[0].url)
        with patch.object(urllib.request, "build_opener") as build:
            opener = build.return_value
            for status, final, headers in [(302, url, {}), (206, url, {}), (200, INGESTION[0].url, {}),
                                           (200, url, {"Content-Encoding": "gzip"}),
                                           (200, url, {"Content-Length": "5"})]:
                response = BytesIO(b"data")
                response.status = status
                response.geturl = lambda: final
                response.headers = headers
                opener.open.return_value = response
                with self.subTest(status=status, headers=headers), self.assertRaises(InventoryError):
                    source.worker(url, 20)
            handlers = build.call_args.args
            self.assertTrue(any(isinstance(h, urllib.request.ProxyHandler) and not h.proxies for h in handlers))
            self.assertTrue(any(isinstance(h, source.NoRedirects) for h in handlers))
            request = opener.open.call_args.args[0]
            self.assertEqual(request.get_method(), "GET")
            self.assertEqual(request.full_url, url)
            self.assertEqual({name.lower() for name, _ in request.header_items()}, {"user-agent", "accept-encoding"})


if __name__ == "__main__":
    unittest.main()
