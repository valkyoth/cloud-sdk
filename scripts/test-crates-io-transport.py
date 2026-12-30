"""Exercise registry backoff and failure handling without sleeping or publishing."""
import sys
sys.dont_write_bytecode = True

import hashlib
import io
import json
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import subprocess
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
from urllib.error import HTTPError

import crates_io_transport as tx
import release_crates as release


LIMIT = ("error: failed to publish to registry at https://crates.io\n"
         "  failed to get a 200 OK response, got 429\n  retry-after: 180\n")
DIGEST = "a" * 64


def record(**fields):
    row = dict(name="cloud-sdk", vers="1.1.4", yanked=False, cksum=DIGEST)
    row.update(fields)
    return json.dumps(row).encode() + b"\n"


class Response(io.BytesIO):
    status = 200


class TransportTests(unittest.TestCase):
    def setUp(self):
        # Deliberately simulated Cargo errors must not look like failures in CI logs.
        self.enterContext(redirect_stderr(io.StringIO()))
        self.enterContext(redirect_stdout(io.StringIO()))
        self.verify = self.enterContext(patch.object(release, "verify_release_state"))
        self.enterContext(patch.object(tx.subprocess, "run", side_effect=AssertionError("unexpected command")))
        self.enterContext(patch.object(tx, "open_index", side_effect=AssertionError("unexpected network")))

    def test_explicit_upload_limit_checks_index_before_retry(self):
        events = []
        replies = iter([Mock(returncode=1, stderr=LIMIT), Mock(returncode=0, stderr="")])
        def upload(*args, **kwargs):
            events.append("upload")
            return next(replies)
        with patch.object(tx.subprocess, "run", upload), \
                patch.object(tx, "delay", side_effect=lambda n, why: events.append(n)), \
                patch.object(tx, "indexed", side_effect=lambda *a: events.append("check")):
            tx.upload(["cargo", "publish"], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=Mock())
        self.assertEqual(events, ["upload", 180, "check", "upload"])

    def test_synchronized_updates_wait_only_for_registry_visibility(self):
        names = release.PUBLISH_ORDER
        args = SimpleNamespace(version="1.1.4", dry_run=False)
        plan = {"crates": {name: {"version": "1.1.4"} for name in names}}
        responses = [Response(record(name=name)) for name in names]
        with patch.object(release, "run") as dry_run, \
                patch.object(release, "package_checksum", return_value=DIGEST) as package, \
                patch.object(tx.subprocess, "run", return_value=Mock(returncode=0, stderr="")) as upload, \
                patch.object(tx, "open_index", side_effect=responses) as index, \
                patch.object(tx.time, "sleep") as sleep:
            release.publish_sequence(args, names, plan, "head")
        self.assertEqual(self.verify.call_count, 2 * len(names))
        sleep.assert_not_called()
        self.assertEqual(index.call_count, len(names))
        self.assertEqual(package.call_count, len(names))
        commands = [["cargo", "publish", "--locked", "--registry", "crates-io", "-p", n] for n in names]
        self.assertEqual([c.args[0] for c in upload.call_args_list], commands)
        self.assertEqual([c.args[0] for c in dry_run.call_args_list], [c + ["--dry-run"] for c in commands])

    def test_mixed_release_pacing_credits_index_time_including_on_resume(self):
        names = release.PUBLISH_ORDER[:4]
        plan = {"crates": {name: {"version": "1.2.0", "previous_version": previous}
                           for name, previous in zip(names, ("none", "1.1.4", "none", "1.1.4"))}}
        args = SimpleNamespace(version="1.2.0", dry_run=False)
        for resume in (False, True):
            now = 0
            uploads = []
            def advance(seconds):
                nonlocal now
                now += seconds
            def upload(command, root, name, version, checksum, *, verify_state, initial):
                uploads.append((name, initial, now))
            with self.subTest(resume=resume), patch.object(tx.time, "monotonic", lambda: now), \
                    patch.object(tx.time, "sleep", side_effect=advance) as waits, \
                    patch.object(release, "run"), patch.object(release, "package_checksum", return_value=DIGEST), \
                    patch.object(tx, "wait_index", side_effect=lambda *a: advance(20)), \
                    patch.object(tx, "upload", upload):
                release.publish_sequence(args, names[1:] if resume else names, plan, "head",
                                         prior=names[:1] if resume else ())
            expected = [(names[0], True, 0), (names[1], False, 120),
                        (names[2], True, 660), (names[3], False, 780)]
            self.assertEqual(uploads, expected[1:] if resume else expected)
            self.assertEqual([call.args[0] for call in waits.call_args_list], [100, 520, 100])
            self.assertEqual(now, 800)

    def test_first_publication_retries_have_room_for_longer_delays(self):
        now = 0
        def advance(seconds):
            nonlocal now
            now += seconds
        replies = [Mock(returncode=1, stderr=LIMIT.replace("180", hint)) for hint in ("180", "900", "1")]
        replies.append(Mock(returncode=0, stderr=""))
        with patch.object(tx.time, "monotonic", lambda: now), \
                patch.object(tx.time, "sleep", side_effect=advance) as waits, \
                patch.object(tx.subprocess, "run", side_effect=replies), \
                patch.object(tx, "indexed", return_value=False) as index:
            tx.upload([], ".", "cloud-sdk-scaleway", "1.2.0", DIGEST, verify_state=self.verify, initial=True)
        self.assertEqual([call.args[0] for call in waits.call_args_list], [660, 900, 660])
        self.assertEqual(index.call_count, 3)
        self.assertEqual(self.verify.call_count, 4)

    def test_mixed_release_rechecks_checkout_after_pacing(self):
        args = SimpleNamespace(version="1.2.0", dry_run=False)
        names = release.PUBLISH_ORDER
        plan = {"crates": {name: {"version": "1.2.0", "previous_version":
                                  "none" if name == "cloud-sdk-scaleway" else "1.1.4"} for name in names}}
        def changed(seconds):
            self.verify.side_effect = RuntimeError("HEAD changed")
        with patch.object(tx.time, "sleep", side_effect=changed), patch.object(release, "run"), \
                patch.object(release, "package_checksum", return_value=DIGEST), \
                patch.object(tx, "wait_index") as index, \
                patch.object(tx.subprocess, "run", return_value=Mock(returncode=0, stderr="")) as upload:
            with self.assertRaisesRegex(RuntimeError, "HEAD changed"):
                release.publish_sequence(args, names, plan, "head")
        self.assertEqual(upload.call_count, 1)
        self.assertEqual(index.call_count, 1)

    def test_upload_limit_without_retry_hint_still_backs_off(self):
        limited = Mock(returncode=1, stderr=LIMIT.split("retry-after:")[0])
        with patch.object(tx.subprocess, "run", side_effect=[limited, Mock(returncode=0, stderr="")]), \
                patch.object(tx, "delay") as delay, patch.object(tx, "indexed", return_value=False):
            tx.upload(["cargo", "publish"], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=Mock())
        delay.assert_called_once_with(120, "cloud-sdk: upload limited")

    def test_visible_or_ambiguous_upload_is_not_replayed(self):
        for msg, error in [(LIMIT, RuntimeError), ("download failed: 429", subprocess.CalledProcessError),
                           ("timed out after upload", subprocess.CalledProcessError)]:
            with self.subTest(msg=msg), patch.object(tx.subprocess, "run", return_value=Mock(
                    returncode=1, stderr=msg)) as upload, patch.object(tx, "delay"), \
                    patch.object(tx, "indexed", return_value=True), self.assertRaises(error):
                try:
                    tx.upload([], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=Mock())
                finally:
                    self.assertEqual(upload.call_count, 1)

    def test_persistent_rate_limits_stop_after_four_attempts(self):
        limited = Mock(returncode=1, stderr=LIMIT)
        with patch.object(tx.subprocess, "run", return_value=limited) as upload, \
                patch.object(tx, "delay") as delay, patch.object(tx, "indexed", return_value=False):
            with self.assertRaises(subprocess.CalledProcessError):
                tx.upload([], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=Mock())
            self.assertEqual((upload.call_count, delay.call_count), (4, 3))
        with patch.object(tx, "open_index", side_effect=HTTPError("", 429, "", {}, None)) as read, \
                patch.object(tx, "delay") as delay:
            with self.assertRaises(HTTPError):
                tx.indexed("cloud-sdk", "1.1.4", DIGEST, tx.time.monotonic() + tx.MAX_REGISTRY_WAIT)
            self.assertEqual((read.call_count, delay.call_count), (4, 3))

    def test_wait_for_exact_live_version(self):
        missing = HTTPError("", 404, "", {}, None)
        limited = HTTPError("", 429, "", {"Retry-After": "75"}, None)
        old = record(vers="1.1.3")
        new = record()
        with patch.object(tx, "open_index", side_effect=[missing, limited, Response(old),
                                                      Response(old + new)]), patch.object(tx, "delay") as delay:
            tx.wait_index("cloud-sdk", "1.1.4", DIGEST)
            self.assertEqual([call.args[0] for call in delay.call_args_list], [10, 75, 10])
        for invalid in [new.replace(b"false", b"true"), new.replace(b"cloud-sdk", b"other")]:
            with patch.object(tx, "open_index", return_value=Response(invalid)), self.assertRaises(ValueError):
                tx.wait_index("cloud-sdk", "1.1.4", DIGEST)

    def test_index_polls_and_nested_limits_share_one_clock(self):
        now = [0]
        def sleep(seconds):
            now[0] += seconds
        limited = HTTPError("", 429, "", {"Retry-After": "300"}, None)
        with patch.object(tx.time, "monotonic", side_effect=lambda: now[0]), \
                patch.object(tx.time, "sleep", side_effect=sleep) as waits, \
                patch.object(tx, "open_index", side_effect=[limited, Response(), limited]) as requests:
            with self.assertRaisesRegex(RuntimeError, "wait budget"):
                tx.wait_index("cloud-sdk", "1.1.4", DIGEST)
        self.assertEqual([c.args[0] for c in waits.call_args_list], [300, 10])
        self.assertEqual(requests.call_count, 3)

    def test_upload_and_index_recheck_share_retry_budget(self):
        limited = Mock(returncode=1, stderr=LIMIT.replace("180", "595"))
        with patch.object(tx.time, "monotonic", side_effect=[0, 0, 0, 595, 595, 596]), \
                patch.object(tx.time, "sleep") as waits, patch.object(tx.subprocess, "run", return_value=limited) as upload, \
                patch.object(tx, "open_index", side_effect=HTTPError("", 429, "", {}, None)) as read:
            with self.assertRaisesRegex(RuntimeError, "wait budget"):
                tx.upload([], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=Mock())
        waits.assert_called_once_with(595)
        self.assertEqual(read.call_args.kwargs["timeout"], 5)
        self.assertEqual(upload.call_count, 1)

    def test_deadline_exhaustion_never_schedules_another_attempt(self):
        digest_args = ("cloud-sdk", "1.1.4", DIGEST)
        with patch.object(tx.time, "monotonic", return_value=500), patch.object(tx.time, "sleep") as sleep:
            with self.assertRaisesRegex(RuntimeError, "wait budget"):
                tx.retry_wait(600, 99.1, "read limited")
            sleep.assert_not_called()
        with patch.object(tx.time, "monotonic", side_effect=[0, 0, 1, 601]), \
                patch.object(tx.time, "sleep") as sleep, patch.object(tx, "open_index", return_value=Response()) as read:
            with self.assertRaisesRegex(RuntimeError, "wait budget"):
                tx.wait_index(*digest_args)
            self.assertEqual(read.call_count, 1)
            sleep.assert_not_called()

    def test_exact_record_and_total_limits(self):
        body = record(vers="1.1.3") + record()
        size = len(record()) - 1
        class LimitedStream(io.BytesIO):
            def readline(self, limit=-1):
                if not 0 < limit <= size + 2:
                    raise AssertionError("unbounded read")
                return super().readline(limit)

        with patch.object(tx, "MAX_RECORD_BYTES", size), patch.object(tx, "MAX_INDEX_BYTES", len(body)):
            for valid in (body, body[:-1]):
                self.assertTrue(tx.matches_index(LimitedStream(valid), "cloud-sdk", "1.1.4", DIGEST))
            for invalid, reason in [(body + b" ", "response"), (record() + b" " * (size + 1), "record"),
                                    (b" " + record(), "record")]:
                with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason + " exceeds"):
                    tx.matches_index(LimitedStream(invalid), "cloud-sdk", "1.1.4", DIGEST)

    def test_index_requires_a_unique_matching_checksum(self):
        missing = json.loads(record())
        del missing["cksum"]
        for body in (json.dumps(missing).encode(), record(cksum=None), record(cksum="b" * 64),
                     record(cksum=123), record() + record()):
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, "checksum|duplicate"):
                tx.matches_index(Response(body), "cloud-sdk", "1.1.4", DIGEST)

    def test_upload_limit_checks_local_digest_before_retry(self):
        limited = Mock(returncode=1, stderr=LIMIT)
        with patch.object(tx.subprocess, "run", return_value=limited) as upload, \
                patch.object(tx, "delay"), patch.object(tx, "open_index", return_value=Response(record())), \
                self.assertRaisesRegex(ValueError, "checksum"):
            try:
                tx.upload([], ".", "cloud-sdk", "1.1.4", "b" * 64, verify_state=Mock())
            finally:
                self.assertEqual(upload.call_count, 1)

    def test_mismatch_blocks_dependents_even_on_resume(self):
        args = SimpleNamespace(version="1.1.4", dry_run=False)
        names = ("cloud-sdk", "cloud-sdk-reqwest")
        plan = {"crates": {name: {"version": "1.1.4"} for name in names}}
        for resume in (False, True):
            with self.subTest(resume=resume), patch.object(release, "run"), \
                    patch.object(release, "package_checksum", return_value="b" * 64), \
                    patch.object(tx, "open_index", return_value=Response(record())), patch.object(tx, "upload") as upload:
                with self.assertRaisesRegex(ValueError, "checksum"):
                    release.publish_sequence(args, names[1:] if resume else names, plan, "head",
                                             prior=names[:1] if resume else ())
                self.assertEqual(upload.call_count, 0 if resume else 1)

    def test_first_publication_verifies_owner_after_index_even_on_resume(self):
        names = ("cloud-sdk", "cloud-sdk-reqwest")
        plan = {"crates": {name: {"version": "1.2.0", "previous_version": "none"} for name in names}}
        for resume in (False, True):
            events = []

            def invoke(command, *, dry_run):
                if "--verify-owner" in command:
                    self.assertFalse(dry_run)
                    self.assertEqual(command, ["scripts/check_release_governance.py",
                                               "--verify-owner", names[0]])
                    events.append("owner")
                    raise RuntimeError("owner verification failed")

            args = SimpleNamespace(version="1.2.0", dry_run=False)
            with self.subTest(resume=resume), patch.object(release, "run", side_effect=invoke), \
                    patch.object(release, "package_checksum", return_value=DIGEST), \
                    patch.object(tx, "wait_index", side_effect=lambda *a: events.append("indexed")), \
                    patch.object(tx, "upload") as upload:
                with self.assertRaisesRegex(RuntimeError, "owner verification"):
                    release.publish_sequence(args, names[1:] if resume else names, plan, "head",
                                             prior=names[:1] if resume else ())
                self.assertEqual(events, ["indexed", "owner"])
                self.assertEqual(upload.call_count, 0 if resume else 1)
                args.dry_run = True
                release.publish_sequence(args, names, plan, "head")
                self.assertEqual(events, ["indexed", "owner"])

    def test_digest_comes_from_a_fresh_package(self):
        targets = []
        def pack(command, *, dry_run):
            self.assertFalse(dry_run)
            target = Path(command[command.index("--target-dir") + 1])
            self.assertFalse(list(target.iterdir()))
            self.assertEqual(command[:5], ["cargo", "package", "--locked", "--registry", "crates-io"])
            targets.append(target)
            (target / "package").mkdir()
            (target / "package/cloud-sdk-1.1.4.crate").write_bytes(b"candidate")
        with patch.object(release, "run", side_effect=pack):
            for _ in range(2):
                self.assertEqual(release.package_checksum("cloud-sdk", "1.1.4"),
                                 hashlib.sha256(b"candidate").hexdigest())
        self.assertNotEqual(*targets)
        self.assertFalse(any(target.exists() for target in targets))

    def test_retry_rechecks_state_before_second_attempt(self):
        verify = Mock(side_effect=[None, RuntimeError("HEAD changed")])
        with patch.object(tx.subprocess, "run", return_value=Mock(returncode=1, stderr=LIMIT)) as upload, \
                patch.object(tx, "delay"), patch.object(tx, "indexed", return_value=False):
            with self.assertRaisesRegex(RuntimeError, "HEAD changed"):
                tx.upload([], ".", "cloud-sdk", "1.1.4", DIGEST, verify_state=verify)
        self.assertEqual(upload.call_count, 1)

    def test_partial_or_ambiguous_index_response_is_rejected(self):
        response = Response(record())
        response.status = 206
        with patch.object(tx, "open_index", return_value=response), self.assertRaises(RuntimeError):
            tx.wait_index("cloud-sdk", "1.1.4", DIGEST)
        duplicate = record().replace(b"{", b'{"yanked":true,')
        with self.assertRaisesRegex(ValueError, "duplicate"):
            tx.matches_index(Response(duplicate), "cloud-sdk", "1.1.4", DIGEST)

    def test_bounds_and_retry_times(self):
        with patch.object(tx, "indexed", return_value=False) as read, patch.object(tx, "delay"):
            with self.assertRaises(RuntimeError):
                tx.wait_index("cloud-sdk", "1.1.4", DIGEST)
            self.assertEqual(read.call_count, 31)
        with patch.object(tx.time, "time", return_value=1000):
            self.assertEqual(tx.retry_delay("Thu, 01 Jan 1970 00:25:00 GMT", 120), 500)
            self.assertEqual(tx.retry_delay("1", 120), 120)
        with self.assertRaises(ValueError):
            tx.retry_delay("invalid", 120)
        with self.assertRaises(RuntimeError):
            tx.delay(3601, "rate limit")

    def test_dry_run_never_contacts_registry_or_sleeps(self):
        args = SimpleNamespace(version="1.1.4", dry_run=True)
        with patch.object(tx, "wait_index") as read, patch.object(tx, "delay") as delay, \
                patch.object(tx, "upload") as upload, patch.object(release, "package_checksum") as package:
            release.publish_sequence(args, ["cloud-sdk"], {"crates": {n: {"version": "1.1.4"}
                                     for n in ("cloud-sdk-sanitization", "cloud-sdk")}}, "head", prior=["cloud-sdk-sanitization"])
        for mock in (read, delay, upload, package):
            mock.assert_not_called()


if __name__ == "__main__":
    unittest.main()
