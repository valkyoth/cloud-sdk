#!/usr/bin/env python3
"""C77 CI gate: locked declarations and exact offline fixtures, never the operator entry."""

import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PINNED = ROOT / "provider-drift/scaleway"
LIVE = "read_only_edge_nodes"
CATALOG = "catalog::read_public_catalogs"
EXTENDED = "catalog::read_extended_catalogs"
RECHECK = "catalog::recheck_public_schemas"
CATALOG_HASH = "0cae77b4ecb56310386a764549d56479ae8d298d237a9da48e6e667b6626da2b"
TEST = "scaleway_live"
SCHEMA_HASH = "19ba53db0eab4d575b7b825d683408593c69b892020d576696b579e2bbfab2c8"
EXPECTED = {
    "id": "edge_services/v1beta1/Api/ListNodes",
    "contract_sha256": "c23824166bcedebd176e4754dbdd95c693a8225ffd1346c7412c1641b012b28a",
    "source": "https://www.scaleway.com/en/developers/api/edge-services/v1beta1/schema.yml",
    "owner": 34,
    "method": "GET",
    "path": "/edge-services/v1beta1/nodes",
    "authority": "api.scaleway.com",
    "auth": "X-Auth-Token",
    "responses": ["200"],
    "deprecated": False,
    "disposition": "supported",
    "required_modes": ["blocking", "send", "local"],
    "locality": "global",
    "progress": {"rate": "RetryAfterOnly"},
    "fields": 10,
    "effect": {
        "risk": "Read",
        "retry": "Never",
        "reason": "public-catalog",
        "sensitive_read": False,
        "precondition": False,
    },
}
FIXTURES = {
    "fixtures::exact_unscoped_wire_and_fixture_comparison",
    "fixtures::no_other_method_target_body_scope_or_origin",
    "fixtures::another_public_catalog_cannot_use_the_same_origin",
    "fixtures::redirect_auth_throttle_server_and_transport_failures_are_terminal",
    "fixtures::unexpected_or_oversize_payload_is_not_evidence",
    "fixtures::finite_byte_and_node_boundaries",
    "gate::tests::explicit_invocation_only",
    "gate::tests::ambient_authority_is_rejected_before_io",
    "gate::tests::malformed_home_is_rejected_before_io",
    "gate::tests::outer_deadline_and_failure_are_terminal",
}
UNIX = {
    "gate::tests::live_profiles_require_distinct_approval",
    "catalog::finite_walk_stops_without_retrying_or_following_pages",
    "catalog::primary_and_extended_are_disjoint_and_complete",
    "catalog::recheck_only_visits_previous_typed_rejections",
    "catalog::default_size_catalogs_require_bounded_complete_evidence",
    "catalog::public_catalog_requests_are_exact_unscoped_reads",
    "catalog::invalid_catalog_inventories_do_not_authorize_requests",
    "source::tests::catalog_tokens_are_independently_protected",
    "source::tests::exact_two_lines_and_redacted_token",
    "source::tests::malformed_input_is_cleared_even_on_failure",
    "source::tests::partial_reads_and_overflow_have_a_finite_budget",
    "source::tests::owner_modes_links_and_directory_policy",
    "source::tests::symlink_special_and_bad_length_rejected_before_read",
}
DNS = ("shared::raw_hyper::resolver::tests::blocking::"
       "all_raw_blocking_paths_return_while_dns_is_still_blocked")


def require(ok):
    if not ok:
        raise ValueError("qualification invariant failed")


def unique(pairs):
    row = {}
    for key, value in pairs:
        require(key not in row)
        row[key] = value
    return row


def eligible(rows):
    matches = [
        row for row in rows
        if row.get("id") == EXPECTED["id"]
        or (row.get("authority"), row.get("method"), row.get("path"))
        == (EXPECTED["authority"], EXPECTED["method"], EXPECTED["path"])
    ]
    # Compare JSON types too: False and 0 must not be interchangeable.
    return json.dumps(matches, sort_keys=True) == json.dumps([EXPECTED], sort_keys=True)


def check_pins():
    with (PINNED / "contracts.jsonl").open(encoding="utf-8") as lines:
        require(eligible(json.loads(line, object_pairs_hook=unique) for line in lines))
    inventory = json.loads((PINNED / "inventory.json").read_bytes(), object_pairs_hook=unique)
    entries = [item for item in inventory["sources"] if item["url"] == EXPECTED["source"]]
    require(entries == [{"url": EXPECTED["source"], "sha256": SCHEMA_HASH, "size_bytes": 165623}])
    with gzip.open(PINNED / "sources" / f"{SCHEMA_HASH}.gz", "rb") as source:
        payload = source.read(165624)
    require(len(payload) == 165623 and hashlib.sha256(payload).hexdigest() == SCHEMA_HASH)
    require(not eligible([]) and not eligible([EXPECTED, EXPECTED]))
    for key in EXPECTED:
        require(not eligible([dict(EXPECTED, **{key: None})]))
    for effect in ({"retry": "Allowed"}, {"risk": "Billable"}, {"sensitive_read": True}):
        require(not eligible([dict(EXPECTED, effect={**EXPECTED["effect"], **effect})]))
    require(not eligible([EXPECTED, dict(EXPECTED, id="alternative")]))


def check_catalogs():
    cases = (ROOT / "crates/cloud-sdk-scaleway/tests/scaleway_live/catalog/cases.tsv").read_bytes()
    require(hashlib.sha256(cases).hexdigest() == CATALOG_HASH)
    with (PINNED / "contracts.jsonl").open(encoding="utf-8") as lines:
        rows = [json.loads(line, object_pairs_hook=unique) for line in lines]
    operations = {row["id"]: row for row in rows}
    require(len(operations) == len(rows))
    expected = ("method", "authority", "auth", "responses", "deprecated", "disposition",
                "required_modes", "effect")
    seen = set()
    for line in cases.decode("ascii").splitlines():
        name, digest, target = line.split("\t")
        entry = operations[name]
        require(entry["contract_sha256"] == digest)
        require(name.split("/")[-1].startswith("List") and name != EXPECTED["id"])
        for key in expected:
            require(json.dumps(entry[key], sort_keys=True) == json.dumps(EXPECTED[key], sort_keys=True))
        path, _, query = target.partition("?")
        zone = "fr-par-3" if name.startswith("apple_silicon/") else "fr-par-1"
        require(path == entry["path"].replace("{zone}", zone).replace("{region}", "fr-par"))
        require("{" not in path and path not in seen and path.startswith("/") and "//" not in path)
        seen.add(path)
        if query:
            require(set(query.split("&")) <= {
                "per_page=3", "page_size=3", "include_disabled_types=false",
                "include_disabled=false", "include_beta=false", "include_deprecated=false",
            })
    require(len(seen) == 31)


def check_target():
    manifest = tomllib.loads((ROOT / "crates/cloud-sdk-scaleway/Cargo.toml").read_text("utf-8"))
    tests = [entry for entry in manifest["test"] if entry["name"] == TEST]
    require(tests == [{"name": TEST, "path": "tests/scaleway_live/runner.rs",
                       "required-features": ["control", "blocking-rustls"]}])
    require(manifest["target"]["cfg(unix)"]["dev-dependencies"]["rustix"] == {"workspace": True})
    require("rustix" not in manifest["dependencies"] and "rustix" not in manifest["dev-dependencies"])
    require(not any("live" in name for name in manifest["features"]))


def run(command, environment, timeout):
    result = subprocess.run(
        command, cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True,
        env=environment, timeout=timeout, check=False,
    )
    require(result.returncode == 0)
    return result.stdout.splitlines()


def build(package, name, features, *target):
    # No inherited flags, wrappers, account selection, proxies, or opt-ins.
    allowed = ("PATH", "SystemRoot", "USERPROFILE", "HOME", "RUSTUP_HOME",
               "CARGO_HOME", "CARGO_TARGET_DIR", "RUSTUP_TOOLCHAIN", "TEMP", "TMP")
    env = {key: os.environ[key] for key in allowed if key in os.environ}
    env.update(CARGO_NET_OFFLINE="true", CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0")
    command = ["cargo", "test", "--offline", "--locked", "--no-run", "--message-format=json",
               "-p", package, "--no-default-features", "--features", features, *target]
    paths = [
        item["executable"] for item in map(json.loads, run(command, env, 900))
        if item.get("reason") == "compiler-artifact" and item["target"]["name"] == name
        and item.get("executable") and item["profile"]["test"]
    ]
    require(len(paths) == 1 and Path(paths[0]).is_absolute() and Path(paths[0]).is_file())
    return paths[0]


def check_fixtures():
    # Separate from the build environment. No HOME, terminal, credential, or opt-in.
    env = {"CI": "true"}
    if os.name == "nt":
        env["SystemRoot"] = os.environ["SystemRoot"]
    binary = build("cloud-sdk-scaleway", TEST, "control,blocking-rustls", "--test", TEST)
    names = FIXTURES | (UNIX if os.name == "posix" else set())
    ignored = {LIVE, CATALOG, EXTENDED, RECHECK} if os.name == "posix" else {LIVE}
    require({LIVE, CATALOG, EXTENDED, RECHECK}.isdisjoint(names))
    # Listing is the only use of --ignored. Never invoke the operator test, even to fail it.
    for flags, expected in [(["--list", "--ignored"], ignored), (["--list"], names | ignored)]:
        lines = run([binary, *flags], env, 15)
        require(sorted(line for line in lines if line.endswith(": test"))
                == sorted(f"{name}: test" for name in expected))
    lines = run([binary, "--exact", "--test-threads=1", *sorted(names)], env, 60)
    require(sorted(line for line in lines if line.startswith("test ") and " ... " in line)
            == sorted(f"test {name} ... ok" for name in names))
    # Existing transport test injects a blocked resolver, never the OS resolver.
    resolver = build("cloud-sdk-reqwest", "cloud_sdk_reqwest", "blocking-rustls", "--lib")
    lines = run([resolver, "--exact", DNS], env, 30)
    require(f"test {DNS} ... ok" in lines)


def main():
    require(len(sys.argv) == 1)
    check_pins()
    check_catalogs()
    check_target()
    check_fixtures()
    print("Scaleway C77: pinned catalog reads, offline fixtures and simulated DNS deadline passed; no live run.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, EOFError, ValueError, TypeError, KeyError, subprocess.SubprocessError):
        sys.exit("Scaleway C77 offline guard failed; no live qualification.")
