#!/usr/bin/env sh
set -eu

# Exercise the provider in isolation so workspace feature unification cannot
# conceal an accidental dependency on std or another feature.
cargo test --locked -p cloud-sdk-scaleway --no-default-features
for features in alloc serde std control sigv4 xml aws-query multipart sse generative ingestion remote-read cockpit topics queues registry s3 blocking-rustls async-rustls; do
    cargo check --locked -p cloud-sdk-scaleway --no-default-features --features "$features"
done
cargo test --locked -p cloud-sdk-scaleway --all-features
python3 scripts/check_scaleway_coverage.py --require-complete
python3 scripts/check_scaleway_projections.py
python3 scripts/check_scaleway_signing.py
python3 scripts/scaleway_generative_gate.py
for adapter in blocking-rustls async-rustls; do
    cargo test --locked -p cloud-sdk-scaleway --no-default-features \
        --features "generative,$adapter" --lib generative::
done
python3 scripts/test-scaleway-protocol-execution.py
python3 scripts/scaleway_s3_checksums.py
python3 scripts/check_scaleway_examples.py
python3 scripts/check_scaleway_consumer.py --self-test
cargo clippy --locked -p cloud-sdk-scaleway --all-targets --all-features -- -D warnings
