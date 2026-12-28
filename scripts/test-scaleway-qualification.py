#!/usr/bin/env python3
"""Exercise the Scaleway qualification gates without using a release host or a registry."""

from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPTS = Path(__file__).resolve().parent
COMMON = (
    "scripts/validate-release-metadata.sh",
    "python3 scripts/check_scaleway_selection.py",
    "python3 scripts/check_scaleway_inventory.py --release",
    "python3 scripts/check_scaleway_drift.py --release",
    "scripts/check_cratesio_candidate.sh",
    "scripts/check_scaleway_semver.sh",
    "cargo doc --locked --workspace --all-features --no-deps",
    "scripts/check_robot_wire_fixture.py --fetch",
    "scripts/check_iana_ipv6_registry.py --fetch",
    *(f"cargo deny --manifest-path {path}/Cargo.toml --config deny.toml --locked "
      "check advisories licenses sources" for path in
      ("fuzz", "tests/reqwest-feature-unification", "tools/prepared-coverage-check")),
    "scripts/check_release_provenance.py",
)
GIT = ("git rev-parse HEAD", "git status --porcelain --untracked-files=all")
READY = "scripts/validate-release-readiness.sh v1.2.0"
RELEASE = (READY, GIT[0], "scripts/check_scaleway_candidate.sh",
           "scripts/check_release_governance.py --live", GIT[0], READY)
STUB = r"""#!/bin/sh
set -eu
name="$PROGRAM"
if [ "$#" -gt 0 ]; then name="$name $*"; fi
printf '%s\n' "$name" >> events
if [ "$name" = "$FAIL" ]; then exit 9; fi
case "$name" in
'git rev-parse HEAD')
    if [ -e head ]; then echo "$FINAL_HEAD"; else echo abc; : > head; fi ;;
'git status --porcelain --untracked-files=all')
    if [ -e status ]; then echo "$FINAL_STATUS"; else echo "$INITIAL_STATUS"; : > status; fi ;;
'cargo-semver-checks --version') echo "cargo-semver-checks $VERSION" ;;
'cargo-semver-checks semver-checks '*) test "$CARGO_NET_OFFLINE" = true ;;
'cargo doc '*) test "$RUSTDOCFLAGS" = "-D warnings" ;;
esac
"""


def exercise(gate, **overrides):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "scripts").mkdir()
        (root / "scripts/enforce_bundled_aws_lc.sh").touch()
        for name in {call.split()[0] for call in (*COMMON, *RELEASE, *GIT, "cargo-semver-checks")}:
            executable = root / name
            executable.write_text(STUB.replace("$PROGRAM", name), encoding="ascii")
            executable.chmod(0o700)
        env = dict(PATH=directory, FAIL="", FINAL_HEAD="abc", VERSION="0.52.0",
                   INITIAL_STATUS="", FINAL_STATUS="")
        result = subprocess.run(["/bin/sh", SCRIPTS / gate], cwd=root, env=env | overrides,
                                capture_output=True, timeout=5)
        return result.returncode, tuple((root / "events").read_text(encoding="ascii").splitlines())


class GateTests(unittest.TestCase):
    def test_candidate(self):
        gate = "check_scaleway_candidate.sh"
        self.assertEqual(exercise(gate), (0, GIT + COMMON + GIT))
        for failure in (*GIT, *COMMON):
            code, events = exercise(gate, FAIL=failure)
            self.assertNotEqual(code, 0)
            self.assertEqual(events[-1], failure)
        for setting in ({"FINAL_HEAD": "mutated"}, {"INITIAL_STATUS": "?? new"},
                        {"FINAL_STATUS": " M modified"}):
            self.assertNotEqual(exercise(gate, **setting)[0], 0)

    def test_release(self):
        gate = "release_1_2_gate.sh"
        self.assertEqual(exercise(gate), (0, RELEASE))
        for failure in set(RELEASE):
            code, events = exercise(gate, FAIL=failure)
            self.assertNotEqual(code, 0)
            self.assertEqual(events[-1], failure)
        self.assertNotEqual(exercise(gate, FINAL_HEAD="mutated")[0], 0)

    def test_semver(self):
        gate = "check_scaleway_semver.sh"
        version = "cargo-semver-checks --version"
        commands = tuple(
            f"cargo-semver-checks semver-checks --baseline-rev v1.1.4 --release-type minor {profile} "
            "-p cloud-sdk -p cloud-sdk-reqwest -p cloud-sdk-sanitization "
            "-p cloud-sdk-testkit -p cloud-sdk-hetzner -p cloud-sdk-cratesio"
            for profile in ("--default-features", "--all-features")
        )
        self.assertEqual(exercise(gate), (0, (version, *commands)))
        self.assertEqual(exercise(gate, VERSION="0.49.0"), (1, (version,)))
        for command in commands:
            code, events = exercise(gate, FAIL=command)
            self.assertNotEqual(code, 0)
            self.assertEqual(events[-1], command)


if __name__ == "__main__":
    unittest.main()
