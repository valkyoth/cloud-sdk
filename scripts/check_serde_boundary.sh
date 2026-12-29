#!/usr/bin/env sh
set -eu

. scripts/enforce_bundled_aws_lc.sh

default_tree=$(cargo tree --locked -p cloud-sdk-hetzner --no-default-features --edges normal,build)
if printf '%s\n' "$default_tree" | grep -Eq '(^|[[:space:]])serde(_json)? v'; then
    echo "serde boundary: serde entered the default normal graph" >&2
    exit 1
fi

feature_tree=$(
    cargo tree --locked -p cloud-sdk-hetzner --no-default-features --features serde \
        --edges no-dev,features
)
if ! printf '%s\n' "$feature_tree" | grep -Fq 'serde feature "alloc"'; then
    echo "serde boundary: optional graph is missing serde alloc" >&2
    exit 1
fi
if printf '%s\n' "$feature_tree" | grep -Fq 'serde feature "std"'; then
    echo "serde boundary: serde std must not enter the optional graph" >&2
    exit 1
fi
if printf '%s\n' "$feature_tree" | grep -Eq '(^|[[:space:]])serde_json[[:space:]]'; then
    echo "serde boundary: serde_json must remain a development dependency" >&2
    exit 1
fi
test_tree=$(
    cargo tree --locked -p cloud-sdk-hetzner --no-default-features --features serde \
        --edges dev,features
)
if ! printf '%s\n' "$test_tree" | grep -Fq 'serde_json feature "alloc"' ||
    printf '%s\n' "$test_tree" | grep -Fq 'serde_json feature "std"'; then
    echo "serde boundary: examples and tests require alloc-only serde_json" >&2
    exit 1
fi
sanitization_features=$(
    cargo tree --locked -p cloud-sdk-hetzner --no-default-features --features serde \
        --edges no-dev,features --invert cloud-sdk-sanitization
)
if ! printf '%s\n' "$sanitization_features" |
    grep -Fq 'cloud-sdk-sanitization feature "alloc"'; then
    echo "serde boundary: checked secret responses are missing sanitization alloc" >&2
    exit 1
fi
if printf '%s\n' "$sanitization_features" |
    grep -Fq 'cloud-sdk-sanitization feature "std"'; then
    echo "serde boundary: sanitization std must not enter the optional graph" >&2
    exit 1
fi

cargo check --locked -p cloud-sdk-hetzner --no-default-features
cargo check --locked -p cloud-sdk-hetzner --no-default-features --features serde
cargo test --locked -p cloud-sdk-hetzner --all-features serde
