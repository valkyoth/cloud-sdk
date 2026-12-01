#!/usr/bin/env python3
"""Generate exhaustive service-typed Hetzner Storage client methods."""

from __future__ import annotations

import argparse

import generate_cloud_client_methods as shared

OUTPUT = shared.ROOT / "crates/cloud-sdk-hetzner/src/client/storage.rs"
EXPECTED_STORAGE_OPERATIONS = 31


def render() -> str:
    return shared.render_service(
        service="storage",
        service_label="Storage",
        type_prefix="Storage",
        service_marker="StorageService",
        expected_operations=EXPECTED_STORAGE_OPERATIONS,
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--inference", action="store_true", help="generate Console inference methods instead")
    args = parser.parse_args()
    if args.inference:
        output = OUTPUT.with_name("inference.rs")
        generated = shared.render_service(service="inference", service_label="Inference",
            type_prefix="Inference", service_marker="InferenceService", expected_operations=10)
    else:
        output = OUTPUT
        generated = render()
    if args.check:
        if not output.exists() or output.read_text(encoding="ascii") != generated:
            raise SystemExit(f"{output.name} client methods are stale; regenerate them")
        print(f"{output.name} client methods are current.")
        return 0
    output.write_text(generated, encoding="ascii")
    print(f"generated {output.name} client methods")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
