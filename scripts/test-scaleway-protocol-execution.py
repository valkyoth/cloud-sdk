#!/usr/bin/env python3
"""Prove a missing, ignored or duplicate isolated test never counts as coverage."""

from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import check_scaleway_protocol_execution as check
from scaleway_s3_inventory import INVENTORY, execution_links
from scaleway_source_fetch import InventoryError


class ProtocolEvidence(unittest.TestCase):
    def execute(self, output, status=0):
        with patch.object(check.subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], status, stdout=output)
            check.exercise("s3", "storage::one")
            args, = run.call_args.args
            self.assertEqual(args, [
                "cargo", "test", "--offline", "--locked", "-p", "cloud-sdk-scaleway",
                "--no-default-features", "--features", "s3", "--lib", "storage::one",
                "--", "--exact", "--format=pretty", "--color=never", "--test-threads=1",
            ])
            self.assertEqual(run.call_args.kwargs["timeout"], 1800)

    def test_require_exact_isolated_test_and_summary(self):
        ok = b"test storage::one ... ok\n"
        summary = b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out\n"
        self.execute(ok + summary)
        for data in [b"", summary, ok, ok + ok + summary, ok + summary + summary,
                     b"test storage::one ... ignored\n" + summary,
                     b"test storage::other ... ok\n" + summary,
                     ok + summary.replace(b"1 passed", b"0 passed"),
                     ok + summary.replace(b"0 ignored", b"1 ignored"),
                     b"x" * 65536 + b"\n" + ok + summary]:
            with self.subTest(length=len(data)), self.assertRaises(InventoryError):
                self.execute(data)
        with self.assertRaises(InventoryError):
            self.execute(ok + summary, 1)

    def test_isolated_integration_target(self):
        summary = b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out\n"
        with patch.object(check.subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, stdout=b"test queues::one ... ok\n" + summary)
            check.exercise("queues", ("messaging_submit", "queues::one"))
            command, = run.call_args.args
            self.assertEqual(command[8:12], ["queues", "--test", "messaging_submit", "queues::one"])
            with self.assertRaises(InventoryError):
                check.exercise("queues", ("messaging_submit", "queues::other"))

    def test_queue_action_binding(self):
        reference = check.TABLES.parent / "tests/messaging_submit/queues.tsv"
        rows = reference.read_bytes().splitlines()
        self.assertEqual(len(check.fixture_links("queues", 55)), 14)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            path = root / "tests/messaging_submit/queues.tsv"
            path.parent.mkdir(parents=True)
            fields = rows[0].split(b"\t")
            for index in range(4):
                changed = fields.copy()
                changed[index] += b"x"
                path.write_bytes(b"\n".join([b"\t".join(changed), *rows[1:]]))
                with self.assertRaises(InventoryError):
                    check.fixture_links("queues", 55, tables=root / "src")

    def test_cockpit_requires_every_row_and_unique_complete_expansion(self):
        relative = Path("tests/cockpit/observed.tsv")
        rows = (check.TABLES.parent / relative).read_bytes().splitlines()
        observed = check.fixture_links("cockpit", 65)
        self.assertEqual(len(observed), 55)
        self.assertTrue(check.DEDICATED.isdisjoint(observed))
        with tempfile.TemporaryDirectory() as work:
            tables = Path(work) / "src"
            target = tables.parent / relative
            target.parent.mkdir(parents=True)
            for changed in [rows[:-1], [*rows, rows[0]],
                            [row.replace(b"managerstatus,", b"") for row in rows],
                            [row.replace(b"managerstatus", b"managerbuild") for row in rows],
                            [row.replace(b"managerstatus", b"manager?") for row in rows],
                            [rows[0] + b"0", *rows[1:]]]:
                target.write_bytes(b"\n".join(changed))
                with self.assertRaises(InventoryError):
                    check.fixture_links("cockpit", 65, tables=tables)

    def test_dedicated_cockpit_exchange_keeps_method_path_and_digest(self):
        digest = "2511994479374cc7afc5de75171bf7a37d43a904e261aa43c80744a3e35b8009"
        self.assertEqual(set(check.dedicated(check.REMOTE_READ, digest)), {check.REMOTE_READ})
        for key, changed in [(check.LOG_TAIL, digest), (check.REMOTE_READ, "0" * 64)]:
            with self.assertRaises(InventoryError):
                check.dedicated(key, changed)

    def test_sources_are_complete_and_disjoint(self):
        row = {"s3/op": {"owner": 24}}
        suite = ("s3", "storage::one", 1, lambda: row)
        with patch.object(check, "SUITES", (suite,)), patch.object(check, "exercise") as run:
            self.assertEqual(check.combined({}, replay=False), row)
            run.assert_not_called()
            self.assertEqual(check.combined({}, replay=True), row)
            run.assert_called_once_with("s3", "storage::one")
            with self.assertRaises(InventoryError):
                check.combined(row, replay=False)
        for suites in [(suite, suite), (("s3", "storage::one", 2, lambda: row),)]:
            with patch.object(check, "SUITES", suites), self.assertRaises(InventoryError):
                check.combined({}, replay=False)

    def test_observed_route_method_and_ledger_binding(self):
        relative = Path("registry/tests/evidence.tsv")
        rows = (check.TABLES / relative).read_bytes().splitlines()
        first = rows[0]
        self.assertEqual(len(check.fixture_links("registry", 29)), 9)
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / relative
            path.parent.mkdir(parents=True)
            for mutation in [None, first + b"\n" + first, first.replace(b"/1", b"/999"),
                             first.replace(b"registry_check", b"registry_get_blob"),
                             first.replace(b"\tGET\t", b"\tPUT\t"),
                             first[:-1], first[:-1] + b"0", b"malformed"]:
                changed = rows[1:] if mutation is None else [mutation] + rows[1:]
                path.write_bytes(b"\n".join(changed))
                with self.assertRaises(ValueError):
                    check.fixture_links("registry", 29, tables=Path(work))

    def test_swapping_two_valid_action_labels_cannot_rebind_an_exchange(self):
        examples = [
            ("registry/tests/evidence.tsv", "registry", 29),
            ("generative/tests/json.tsv", "generative_json", 72),
        ]
        for relative, name, owner in examples:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                path = root / relative
                path.parent.mkdir(parents=True)
                data = (check.TABLES / relative).read_bytes()
                path.write_bytes(data)
                self.assertTrue(check.fixture_links(name, owner, tables=root))
                rows = [line.split(b"\t") for line in data.splitlines()]
                self.assertEqual(rows[0][1], rows[1][1])
                rows[0][2], rows[1][2] = rows[1][2], rows[0][2]
                path.write_bytes(b"\n".join(b"\t".join(row) for row in rows))
                with self.assertRaises(InventoryError):
                    check.fixture_links(name, owner, tables=root)

    def test_cost_and_preconditions_are_part_of_generative_execution(self):
        relative = "generative/tests/json.tsv"
        data = (check.TABLES / relative).read_bytes()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            path = root / relative
            path.parent.mkdir(parents=True)
            for change in (data.replace(b"BillableMutation", b"Mutation"),
                           data.replace(b"\tfalse", b"\ttrue"),
                           data.replace(b"\tfalse", b"")):
                self.assertNotEqual(data, change)
                path.write_bytes(change)
                with self.assertRaises(ValueError):
                    check.fixture_links("generative_json", 72, tables=root)

    def test_real_s3_bindings_are_pinned_to_the_reviewed_contract(self):
        self.assertEqual(len(execution_links()), 57)
        rows = (INVENTORY.parent.parent / "contracts.jsonl").read_bytes().splitlines()
        first = next(line for line in rows if b'"id":"s3/' in line and b'"owner":' in line
                     and b'"owner":null' not in line)
        with tempfile.TemporaryDirectory() as work:
            ledger = Path(work) / "contracts.jsonl"
            for change in (None, first + b"\n" + first, first.replace(
                    b'"contract_sha256":"', b'"contract_sha256":"0', 1)):
                modified = [r for r in rows if r != first]
                if change:
                    modified.append(change)
                ledger.write_bytes(b"\n".join(modified) + b"\n")
                with self.assertRaises(SystemExit):
                    execution_links(contracts=ledger)


if __name__ == "__main__":
    unittest.main()
