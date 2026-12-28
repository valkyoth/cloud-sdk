#!/usr/bin/env sh
set -eu

# Only the six previously published packages have a v1.1.4 API to compare.
# This is a local release-host tool, never a build dependency.
expected="0.52.0"
# Cargo can prefer its own bin directory over the operator's PATH. Check
# and execute the same standalone binary even with multiple installations.
if [ "$(cargo-semver-checks --version)" != "cargo-semver-checks $expected" ]; then
    echo "Scaleway: install cargo-semver-checks $expected on the release host" >&2
    exit 1
fi

export CARGO_NET_OFFLINE=true
for profile in --default-features --all-features; do
    cargo-semver-checks semver-checks --baseline-rev v1.1.4 --release-type minor "$profile" \
        -p cloud-sdk -p cloud-sdk-reqwest -p cloud-sdk-sanitization \
        -p cloud-sdk-testkit -p cloud-sdk-hetzner -p cloud-sdk-cratesio
done
