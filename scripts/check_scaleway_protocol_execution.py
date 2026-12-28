#!/usr/bin/env python3
"""Replay each data-plane evidence producer in a fresh offline test process."""

from functools import partial
from pathlib import Path
import re
import subprocess
import sys

from provider_drift_model import read_bounded_bytes
from scaleway_compatibility import require
from scaleway_inventory import ROOT, load_json
from scaleway_s3_inventory import execution_links as s3_links

TABLES = ROOT / "crates/cloud-sdk-scaleway/src"
LEDGER = ROOT / "provider-drift/scaleway/contracts.jsonl"


REMOTE_READ = "cockpit/metrics/POST/prometheus/api/v1/read"
LOG_TAIL = "cockpit/logs/GET/loki/api/v1/tail"
DEDICATED = {REMOTE_READ, LOG_TAIL}

# Method alone cannot distinguish e.g. getting a blob and a manifest.
# Bind the executed Rust action to the independently pinned OCI path.
REGISTRY = {
    ("GET", "/v2/"): "registry_check",
    ("GET", "/v2/<name>/blobs/<digest>"): "registry_get_blob",
    ("GET", "/v2/<name>/manifests/<reference>"): "registry_get_manifest",
    ("HEAD", "/v2/<name>/blobs/<digest>"): "registry_head_blob",
    ("HEAD", "/v2/<name>/manifests/<reference>"): "registry_head_manifest",
    ("POST", "/v2/<name>/blobs/uploads/"): "registry_start_upload",
    ("PATCH", "/v2/<name>/blobs/uploads/<reference>"): "registry_append_chunk",
    ("PUT", "/v2/<name>/blobs/uploads/<reference>?digest=<digest>"): "registry_finish_upload",
    ("PUT", "/v2/<name>/manifests/<reference>"): "registry_put_manifest",
}


def dedicated(key: str, digest: str, ledger: Path = LEDGER) -> dict:
    """Single exact-wire typed exchange with its own transport or media type."""
    data = read_bounded_bytes(ledger, "Scaleway ledger", 16 * 1024 * 1024)
    record, = (r for r in map(load_json, data.splitlines()) if r["id"] == key)
    require(key in DEDICATED and record["owner"] == 65 and
            record["disposition"] == "supported" and record["contract_sha256"] == digest
            and key == "cockpit/" + key.split("/")[1] + "/" + record["method"] + record["path"],
            "dedicated endpoint drift")
    return {key: {"owner": 65, "contract_sha256": digest, "modes": ["blocking", "send", "local"]}}


def fixture_links(name: str, owner: int, tables: Path = TABLES, ledger: Path = LEDGER) -> dict:
    """Compare the exact table consumed by the Rust test with the reviewed source rows."""
    if name.startswith("generative_"):
        path = tables / "generative/tests" / (name.removeprefix("generative_") + ".tsv")
    elif name in {"queues", "topics"}:
        path = tables.parent / "tests/messaging_submit" / (name + ".tsv")
    elif name == "cockpit":
        path = tables.parent / "tests/cockpit/observed.tsv"
    else:
        path = tables / name / "tests/evidence.tsv"
    data = read_bounded_bytes(path, name, 128 * 1024)
    observed, ids, operations, reviews = {}, set(), {}, {}
    for line in data.decode("ascii").splitlines():
        if name.startswith("generative_"):
            key, method, operation, digest, risk, precondition = line.split("\t")
            reviews[key] = (risk, precondition)
            action = key.removeprefix("generative_apis/v1/OpenaiApi/").replace("/", "_")
            require(re.sub(r"[A-Z]", lambda m: "_" + m.group().lower(), action) == operation,
                    "mismatched generative action")
        else:
            key, method, operation, digest = line.split("\t")
        require(key and key not in observed, f"{name} duplicate fixture key")
        operations[key] = operation
        if name in {"queues", "topics"}:
            require(operation == key.rsplit("/", 1)[-1].lower(), f"{name} action mismatch")
        for label in operation.split(",") if name == "cockpit" else (operation,):
            require(label not in ids and re.fullmatch(r"[a-z0-9_]+", label),
                    f"{name} duplicate or malformed operation ID")
            ids.add(label)
        require(re.fullmatch(r"[0-9a-f]{64}", digest), f"{name} malformed digest")
        observed[key] = (method, digest)
    if name == "cockpit":
        require(len(ids) == 68, "Cockpit wildcard expansion drift")
    expected = {}
    source = read_bounded_bytes(ledger, "Scaleway ledger", 16 * 1024 * 1024)
    for row in map(load_json, source.splitlines()):
        if row["owner"] != owner:
            continue
        key = row["id"]
        if name == "cockpit" and key in DEDICATED:
            continue
        require(key not in expected, f"{name} duplicate ledger identity")
        if name.startswith("generative_"):
            effect = row["effect"]
            require(effect["retry"] == "Never" and isinstance(effect["precondition"], bool)
                    and reviews.get(key) == (effect["risk"], str(effect["precondition"]).lower()),
                    "generative cost, retry or observation policy drift")
        if name == "registry":
            require(key in operations and
                    operations[key] == REGISTRY.get((row["method"], row["path"])),
                    "registry action does not match the reviewed method and path")
        expected[key] = (row["method"], row["contract_sha256"])
    require(observed and expected == observed, f"{name} protocol evidence drift")
    return {key: {"owner": owner, "contract_sha256": digest, "modes": ["blocking", "send", "local"]}
            for key, (_, digest) in observed.items()}

# Accepted evidence cannot rely on another test populating the same counters.
SUITES = (
    ("generative", "generative::tests::events::all_events_exchanges",
     3, partial(fixture_links, "generative_events", 74)),
    ("generative", "generative::tests::batch::all_batch_exchanges",
     6, partial(fixture_links, "generative_batch", 73)),
    ("generative", "generative::tests::all_json_exchanges",
     5, partial(fixture_links, "generative_json", 72)),
    ("ingestion", "ingestion::tests::http::every_http_representation_on_all_three_drivers",
     7, partial(fixture_links, "ingestion", 66)),
    ("cockpit", "cockpit::tail::tests::log_tail_exact_wss_three_modes", 1,
     partial(dedicated, LOG_TAIL, "2ea471a2c45daddefd9f51864d2aa4628f3f04fad0a1c9b85c098d98a17c24aa")),
    ("remote-read", ("remote_read", "remote_read_exact_post_and_decode_all_three_modes"), 1,
     partial(dedicated, REMOTE_READ, "2511994479374cc7afc5de75171bf7a37d43a904e261aa43c80744a3e35b8009")),
    ("cockpit", ("cockpit", "matrix::every_concrete_operation_in_three_modes"),
     55, partial(fixture_links, "cockpit", 65)),
    ("s3", "storage::tests::coverage::every_supported_contract_executes", 57, s3_links),
    ("registry", "registry::tests::all_routes_execute", 9, partial(fixture_links, "registry", 29)),
    ("queues", ("messaging_submit", "queues::every_queue_action_signed_and_submitted_in_three_modes"),
     14, partial(fixture_links, "queues", 55)),
    ("topics", ("messaging_submit", "topics::management_publish_and_subscription_lifecycle_in_all_modes"),
     13, partial(fixture_links, "topics", 56)),
)


def exercise(feature: str, test: str | tuple[str, str]) -> None:
    if isinstance(test, tuple):
        target, test = test
        selector = ["--test", target]
    else:
        selector = ["--lib"]
    command = ["cargo", "test", "--offline", "--locked", "-p", "cloud-sdk-scaleway",
               "--no-default-features", "--features", feature, *selector, test,
               "--", "--exact", "--format=pretty", "--color=never", "--test-threads=1"]
    result = subprocess.run(command, cwd=ROOT, timeout=1800, stdout=subprocess.PIPE)
    require(result.returncode == 0, f"{feature} fixtures failed")
    require(len(result.stdout) <= 64 * 1024, "oversized protocol fixture output")
    tests = [line for line in result.stdout.decode("utf-8").splitlines() if line.startswith("test ")]
    require(len(tests) == 2 and tests[0] == f"test {test} ... ok"
            and tests[1].startswith("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            f"{feature} missing or incomplete isolated evidence")


def combined(control: dict, *, replay: bool) -> dict:
    result = dict(control)
    for feature, test, expected_count, links in SUITES:
        observed = links()
        require(len(observed) == expected_count, f"{feature} incomplete protocol inventory")
        require(result.keys().isdisjoint(observed), f"{feature} duplicate evidence source")
        if replay:
            exercise(feature, test)
        result.update(observed)
    return result


if __name__ == "__main__":
    try:
        protocols = combined({}, replay=True)
        print(f"Scaleway isolated data planes: {len(protocols)} operations across {len(SUITES)} suites")
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.SubprocessError) as error:
        print(f"Scaleway protocol evidence: {error}", file=sys.stderr)
        raise SystemExit(1) from None
