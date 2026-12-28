#!/usr/bin/env sh
set -eu

. scripts/enforce_bundled_aws_lc.sh

# Never calls a live cloud operation, changes a cloud resource, or publishes.
# This is also the common qualification step of the post-review release gate.
require_clean() {
    status="$(git status --porcelain --untracked-files=all)"
    if [ -n "$status" ]; then
        echo "Scaleway candidate: clean tracked and untracked state required" >&2
        exit 1
    fi
}

reviewed_head="$(git rev-parse HEAD)"
require_clean
scripts/validate-release-metadata.sh
python3 scripts/check_scaleway_selection.py
python3 scripts/check_scaleway_inventory.py --release
python3 scripts/check_scaleway_drift.py --release
scripts/check_cratesio_candidate.sh
scripts/check_scaleway_semver.sh
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
scripts/check_robot_wire_fixture.py --fetch
scripts/check_iana_ipv6_registry.py --fetch
for manifest in fuzz/Cargo.toml tests/reqwest-feature-unification/Cargo.toml tools/prepared-coverage-check/Cargo.toml; do
    cargo deny --manifest-path "$manifest" --config deny.toml --locked check advisories licenses sources
done
scripts/check_release_provenance.py

test "$(git rev-parse HEAD)" = "$reviewed_head"
require_clean
printf '%s\n' "Candidate checks passed on $reviewed_head. Independent review, GitHub and release approvals are separate."
